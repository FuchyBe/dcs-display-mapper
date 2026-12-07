use dcs_display_mapper::bindings::lua_table::parse;
#[test]
fn truncated_and_garbage_never_panic() {
    let ok = "local diff = {\n\t[\"keyDiffs\"] = {\n\t\t[\"d1\"] = {\n\t\t\t[\"added\"] = {\n\t\t\t\t[1] = {\n\t\t\t\t\t[\"key\"] = \"JOY_BTN1\",\n\t\t\t\t\t[\"reformers\"] = {\n\t\t\t\t\t\t[1] = \"JOY_BTN5 - T\",\n\t\t\t\t\t},\n\t\t\t\t},\n\t\t\t},\n\t\t\t[\"name\"] = \"Gear \\\"x\\\" [[y]]\",\n\t\t},\n\t},\n}\nreturn diff\n";
    let b = ok.as_bytes();
    for n in 0..b.len() {
        if let Ok(s) = std::str::from_utf8(&b[..n]) { let _ = parse(s); }
    }
    let mut x: u64 = 7; let alpha: &[u8] = b"{}[]\"=,;-\\ \n1aZ'._()";
    for _ in 0..200000 {
        let mut s = String::new();
        for _ in 0..(x % 60) { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); s.push(alpha[(x >> 33) as usize % alpha.len()] as char); }
        let _ = parse(&format!("local t = {s}"));
    }
}
#[test]
fn deep_nesting_does_not_overflow() {
    let s = format!("local t = {}{}", "{".repeat(200_000), "}".repeat(200_000));
    let _ = parse(&s);
}
