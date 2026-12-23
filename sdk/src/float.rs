//! For a program that calculates with floating-point numbers.
//!
//! Every program may write `f64` and calculate with it. Usually that is done
//! without the registers for such numbers: the target most programs are built
//! for has none, and each sum and each product is a call of a function that puts
//! it together out of whole numbers. That is good enough for a percentage. A
//! program that draws curves or works on pictures or sound asks for the
//! registers. It takes three things:
//!
//! * the word `float` behind its name in `programs.txt`, so that the build tools
//!   build it for the target that has them,
//! * `features = ["float"]` for this crate in its `Cargo.toml`,
//! * [`math`] for what `core` does not have: `math::sin(x)`, `math::sqrt(x)`.
//!
//! Everything else is as for any program. The system keeps the registers of each
//! program apart, those for vectors included: 128 bits on every processor, and
//! wider ones where [`crate::cpu::has`] says so.
//!
//! The target is called `x86_64-unknown-linux-musl`, but the program has neither
//! Linux nor its C library underneath. So the crates it uses have to be `no_std`,
//! like those of any program here. One that calls Linux all the same runs an
//! instruction that DuffOS does not have, and the program is ended.

/// The functions of mathematics for `f64`, and with an `f` at the end of their
/// names for `f32`: the crate `libm` of the Rust project.
pub use libm as math;
