use super::*;
use std::net::SocketAddr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TestConfig;

impl Config for TestConfig {
    type Input = u8;
    type State = Vec<u8>;
    type Address = SocketAddr;
}

/// Compile-time assertion that `Session` is object-safe.
///
/// If someone adds a method with `Self` return or method-level generics,
/// this will fail to compile.
fn _assert_object_safe(_: &dyn Session<TestConfig>) {}
