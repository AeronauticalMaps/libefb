# OFMX Parser

> [!NOTE]
> This library is incomplete and reads only a few features for now.

This crate reads [OFMX] 0.1 and 0.2 snapshots, the exchange format of
open flightmaps that is forked from AIXM 4.5, as a stream, so a
national data set is never loaded into memory as a whole. An invalid
record doesn't fail the snapshot but is listed in its errors.

The following example reads a snapshot from a file and prints what it
contains:

```rust
use std::fs::File;
use std::io::BufReader;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let file = File::open("ofmx_ek.ofmx")?;
    let snapshot = ofmx::read_snapshot(BufReader::new(file))?;

    for error in snapshot.errors() {
        eprintln!("{error}");
    }

    println!(
        "{} effective {}: {} designated points",
        snapshot.version(),
        snapshot.effective_date(),
        snapshot.designated_points().len(),
    );

    Ok(())
}
```

[OFMX]: https://gitlab.com/openflightmaps/ofmx
