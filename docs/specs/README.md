
# Formal Specifications

This directory contains formal specification documents for the Fortress Rollback library.

## Documents

| Document                                     | Description                                            |
| -------------------------------------------- | ------------------------------------------------------ |
| [formal-spec.md](formal-spec.md)             | Core formal specifications using TLA+ notation         |
| [api-contracts.md](api-contracts.md)         | API preconditions, postconditions, and invariants      |
| [determinism-model.md](determinism-model.md) | Determinism requirements and verification              |
| [consensus-posture.md](consensus-posture.md) | Consensus literature review and CAP posture            |
| [spec-divergences.md](spec-divergences.md)   | Documented differences between spec and implementation |
| [confirmed-frame-fold.md](confirmed-frame-fold.md) | Design notes for the `P2PSession` confirmed-frame fold |
| [hot-join-lifecycle.md](hot-join-lifecycle.md) | Design notes for hot-join and N-peer reactivation |
| [coordinated-removal.md](coordinated-removal.md) | Protocol notes for removing a peer from a `P2PSession` |
| [protocol-review.md](protocol-review.md) | Proposal: what to keep, change or remove in the protocol |

## Related Resources

- [TLA+ Specifications](https://github.com/wallstop/fortress-rollback/blob/main/specs/tla/README.md) - Runnable TLA+ model checking specifications
- [Z3 Verification Tests](https://github.com/wallstop/fortress-rollback/blob/main/tests/verification/z3.rs) - Z3 SMT solver verification tests
