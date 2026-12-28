Programs as they were released with earlier versions of DuffOS, one folder
for each version. The scenario k-old-programs puts them on the volume and
starts them: a program that ran on an earlier DuffOS runs on this one (the
promise at the top of crates/abi/src/lib.rs).

They are never built again and never replaced. When one of them does not run
any more, the system has broken the promise, and the system is what has to be
put right. The file SHA256SUMS says what they are, and a test of xtask holds
them against it; by hand:

    cd tests/frozen && sha256sum --check SHA256SUMS

(Until version 0.6.0 the same sources built in another folder gave files with
other sums: the names of the functions in a program held a sum over the place of
the sources.)

0.6.0   hello.app, faults.app and notepad.app, against version 1 of the
        contract. Built with Rust 1.98.1 from the programs' commit 42ace44
        and the SDK of v0.6.0 (this repository's commit 415695b), by "cargo
        xtask build": it leaves them, without the ending, in
        target/x86_64-unknown-none/release of the programs' folder.
        knock.app, which goes to the network, came here later than the
        others: made from the same two commits with the same Rust when the
        firewall was written, and tried by n-fw-old.

A later release adds a folder of its own when it adds calls that are worth
being tried this way: a few small programs that make them, as they were
released.
