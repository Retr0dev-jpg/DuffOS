//! One name has several addresses, and not each of them answers: how long each is waited for.
//!
//! A computer can have an address of IPv6 that leads nowhere, because something on the way does not work. Whoever waits for it as
//! long as for a slow server waits for nothing with every page. So one that does not answer is given up soon, as long as there is
//! another one to try. Whoever has nothing else gets the whole time.

/// So long an address is tried behind which another one stands. The first question of a connection can be lost on the way, and the
/// second one follows after a second.
pub const NEXT_AFTER_MS: u64 = 2_000;

/// For how long to try an address, if there are `left_ms` for it and for the `others` behind it.
pub fn patience_ms(left_ms: u64, others: usize) -> u64 {
    if others == 0 { left_ms } else { (left_ms / (others as u64 + 1)).min(NEXT_AFTER_MS) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_one_gets_the_rest() {
        assert_eq!(patience_ms(20_000, 0), 20_000);
        assert_eq!(patience_ms(20_000, 1), NEXT_AFTER_MS);
        assert_eq!(patience_ms(20_000, 7), NEXT_AFTER_MS);
        // Where there is little time the others are to have some of it as well.
        assert_eq!(patience_ms(3_000, 1), 1_500);
        assert_eq!(patience_ms(3_000, 2), 1_000);
        assert_eq!((patience_ms(0, 3), patience_ms(0, 0)), (0, 0));
    }
}
