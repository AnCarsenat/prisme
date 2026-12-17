# payloads/linux-calc/ — default payload

Minimal Linux calculator: tickless kernel, single-launcher init, Rust touch-GUI launcher, and
Giac/Xcas via a Rust FFI crate (ADR-0003/0004/0005). Userspace above the FFI boundary is
auto-mergeable; kernel/power bits touching suspend are reviewed.
