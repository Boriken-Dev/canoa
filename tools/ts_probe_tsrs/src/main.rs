fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().unwrap();
    let s = std::fs::read_to_string(&path).unwrap();
    let reps: usize = args.next().map_or(1, |r| r.parse().unwrap());
    let mut times = vec![];
    let mut last = None;
    for _ in 0..reps {
        let t = std::time::Instant::now();
        let r = std::panic::catch_unwind(|| tsrs_probe::strip_ts(&s, "/a.ts"));
        times.push(t.elapsed());
        last = Some(r);
    }
    times.sort();
    match last.unwrap() {
        Ok(Ok(code)) => {
            println!(
                "OK median {:?} min {:?} out {} bytes",
                times[times.len() / 2],
                times[0],
                code.len()
            );
            if std::env::var_os("SHOW").is_some() {
                println!("{code}");
            }
        }
        Ok(Err(e)) => println!("ERR {e}"),
        Err(_) => println!("PANIC"),
    }
}
