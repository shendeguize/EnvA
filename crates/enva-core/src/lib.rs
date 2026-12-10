//! Enva core library — vault format and cryptographic primitives.
//!
//! Provides the AES-256-GCM + Argon2id + HMAC-SHA256 vault engine
//! ([`vault_crypto`]) and the on-disk vault file model, canonical integrity
//! payload, and legacy migration helpers ([`vault_format`]).

pub mod vault_crypto;
pub mod vault_format;
