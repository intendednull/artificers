//! Single-use, connection-bound party proofs.
use crate::{MemberId, RoomCode, valid_party_name};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchKey(pub [u8; 16]);
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchMac(pub [u8; 32]);

impl std::fmt::Debug for WatchKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WatchKey([redacted])")
    }
}
impl std::fmt::Debug for WatchMac {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WatchMac([redacted])")
    }
}

impl WatchKey {
    pub fn sign(
        &self,
        room: &RoomCode,
        nonce: [u8; 16],
        member: MemberId,
        name: &str,
    ) -> Option<WatchMac> {
        if !valid_party_name(name) {
            return None;
        }
        let mut material = self.0.to_vec();
        material.extend_from_slice(room.0.as_bytes());
        let key = blake3::derive_key("artificers 2026 watch proof v1", &material);
        let mut input = nonce.to_vec();
        input.extend_from_slice(&member.0.to_le_bytes());
        input.push(name.len() as u8);
        input.extend_from_slice(name.as_bytes());
        Some(WatchMac(*blake3::keyed_hash(&key, &input).as_bytes()))
    }
    pub(crate) fn verify(
        &self,
        room: &RoomCode,
        nonce: [u8; 16],
        member: MemberId,
        name: &str,
        mac: &WatchMac,
    ) -> bool {
        self.sign(room, nonce, member, name)
            .is_some_and(|expected| bool::from(expected.0.ct_eq(&mac.0)))
    }
}
