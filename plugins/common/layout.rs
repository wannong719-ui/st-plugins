pub type Token = (u32, u32, u32, u32, bool, String);

pub fn joins_cjk(left: &str, right: &str) -> bool {
    let cjk = |ch: char| matches!(ch, '\u{3000}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff01}'..='\u{ff65}' | '\u{20000}'..='\u{323af}');
    left.ends_with(cjk) && right.starts_with(cjk)
}
