//! YaKluu networking core: contact codes, safety numbers, identity, node, connection test.

pub mod contact;
pub mod identity;
pub mod safety;

pub use contact::{ContactCode, ContactError};
pub use identity::{
    load_or_create, KeyStore, KeychainStore, LoadedIdentity, MemoryStore, StoreError,
};
pub use safety::safety_number;

pub mod node;
pub use iroh::endpoint::{Connection, RecvStream, SendStream};
pub use node::{path_of, NetError, NetMode, Node, PathKind, CHAT_ALPN, CONNTEST_ALPN};

pub mod conntest;
pub use conntest::TestReport;
