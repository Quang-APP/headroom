//! Lists the words that have no Vietnamese yet.
fn main() { let have: std::collections::HashSet<_> = headroom::i18n::table().map(|t| t.0).collect(); for w in headroom::i18n::others() { if !have.contains(w.as_str()) { println!("{}", w.replace('\n', "\\n")); } } }
