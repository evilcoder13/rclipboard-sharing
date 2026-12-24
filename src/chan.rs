//! Encrypted message channel (Noise) over TCP. Used between computers and for local commands.
use serde::{de::DeserializeOwned, Serialize};
use snow::{Builder, HandshakeState, StatelessTransportState};
use std::{error::Error, io::{Read, Write}, net::TcpStream, sync::Arc, time::Duration};

pub type Res<T> = Result<T, Box<dyn Error + Send + Sync>>;
const MAX_PLAIN: usize = 65535 - 16;

pub enum Auth<'a> {
    /// A known peer's key is required up front.
    IkInit { key: &'a [u8], peer: &'a [u8] },
    IkResp { key: &'a [u8] },
    /// Pairing: both prove the shared secret and exchange device keys.
    Pair { key: &'a [u8], psk: &'a [u8; 32], init: bool },
    /// Local commands: both prove knowledge of a token file.
    Local { psk: &'a [u8; 32], init: bool },
}

pub struct Reader { s: TcpStream, st: Arc<StatelessTransportState>, n: u64 }
pub struct Writer { s: TcpStream, st: Arc<StatelessTransportState>, n: u64 }

pub fn keypair() -> Res<(Vec<u8>, Vec<u8>)> {
    let k = Builder::new("Noise_IK_25519_ChaChaPoly_BLAKE2s".parse()?).generate_keypair()?;
    Ok((k.private, k.public))
}

pub fn write_frame(s: &mut TcpStream, b: &[u8]) -> Res<()> {
    let mut v = Vec::with_capacity(b.len() + 2);
    v.extend(u16::try_from(b.len())?.to_be_bytes());
    v.extend(b);
    Ok(s.write_all(&v)?)
}
pub fn read_frame(s: &mut TcpStream) -> Res<Vec<u8>> {
    let mut l = [0; 2];
    s.read_exact(&mut l)?;
    let mut v = vec![0; u16::from_be_bytes(l) as usize];
    s.read_exact(&mut v)?;
    Ok(v)
}

/// Runs the handshake. Returns the peer's static key when the pattern has one.
pub fn open(mut s: TcpStream, auth: Auth) -> Res<(Reader, Writer, Option<Vec<u8>>)> {
    s.set_nodelay(true)?;
    s.set_read_timeout(Some(Duration::from_secs(6)))?;
    s.set_write_timeout(Some(Duration::from_secs(20)))?;
    let (mut h, init): (HandshakeState, bool) = match auth {
        Auth::IkInit { key, peer } => (Builder::new("Noise_IK_25519_ChaChaPoly_BLAKE2s".parse()?).local_private_key(key)?.remote_public_key(peer)?.build_initiator()?, true),
        Auth::IkResp { key } => (Builder::new("Noise_IK_25519_ChaChaPoly_BLAKE2s".parse()?).local_private_key(key)?.build_responder()?, false),
        Auth::Pair { key, psk, init } => {
            let b = Builder::new("Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s".parse()?).local_private_key(key)?.psk(3, psk)?;
            (if init { b.build_initiator()? } else { b.build_responder()? }, init)
        }
        Auth::Local { psk, init } => {
            let b = Builder::new("Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s".parse()?).psk(0, psk)?;
            (if init { b.build_initiator()? } else { b.build_responder()? }, init)
        }
    };
    let mut buf = vec![0; 65535];
    let mut mine = init;
    while !h.is_handshake_finished() {
        if mine {
            let n = h.write_message(&[], &mut buf)?;
            write_frame(&mut s, &buf[..n])?;
        } else {
            h.read_message(&read_frame(&mut s)?, &mut buf)?;
        }
        mine = !mine;
    }
    let peer = h.get_remote_static().map(|k| k.to_vec());
    let st = Arc::new(h.into_stateless_transport_mode()?);
    Ok((Reader { s: s.try_clone()?, st: st.clone(), n: 0 }, Writer { s, st, n: 0 }, peer))
}

impl Writer {
    pub fn send_raw(&mut self, body: &[u8]) -> Res<()> {
        let len = u32::try_from(body.len())?.to_be_bytes();
        let mut out = vec![0; 65535];
        let mut first = Vec::with_capacity(4 + body.len().min(MAX_PLAIN - 4));
        first.extend(len);
        let split = body.len().min(MAX_PLAIN - 4);
        first.extend(&body[..split]);
        for part in std::iter::once(&first[..]).chain(body[split..].chunks(MAX_PLAIN)) {
            let n = self.st.write_message(self.n, part, &mut out)?;
            self.n += 1;
            write_frame(&mut self.s, &out[..n])?;
        }
        Ok(())
    }
    pub fn send<T: Serialize>(&mut self, m: &T) -> Res<()> { self.send_raw(&postcard::to_stdvec(m)?) }
}

impl Reader {
    pub fn set_timeout(&self, d: Duration) -> Res<()> { Ok(self.s.set_read_timeout(Some(d))?) }
    fn part(&mut self) -> Res<Vec<u8>> {
        let f = read_frame(&mut self.s)?;
        let mut p = vec![0; f.len()];
        let n = self.st.read_message(self.n, &f, &mut p)?;
        self.n += 1;
        p.truncate(n);
        Ok(p)
    }
    /// Memory grows only as authenticated data arrives, never from the claimed length alone.
    pub fn recv<T: DeserializeOwned>(&mut self, max: usize) -> Res<T> {
        let mut b = self.part()?;
        if b.len() < 4 { return Err("short message".into()); }
        let len = u32::from_be_bytes(b[..4].try_into()?) as usize;
        if len > max { return Err("message too large".into()); }
        b.drain(..4);
        while b.len() < len {
            let p = self.part()?;
            if p.is_empty() { return Err("empty chunk".into()); }
            b.extend(p);
        }
        if b.len() != len { return Err("length mismatch".into()); }
        Ok(postcard::from_bytes(&b)?)
    }
}
