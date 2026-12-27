fn main() { for k in dsp::kinds() { println!("{} {}: {}", k.id, k.params.len(), k.params.iter().map(|p| p.id).collect::<Vec<_>>().join(" ")); } }
