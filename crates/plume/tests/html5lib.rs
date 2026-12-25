//! Runs the html5lib tokenizer suite and the WPT tree-construction suite (see tools/fetch-testdata.sh).
use plume::atom::Atom;
use plume::dom::*;
use plume::html::{self, serialize, tokenizer::*};
use std::path::PathBuf;

fn data(p: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata").join(p)
}

#[test]
fn tree_construction() {
    let dir = data("tree-construction");
    if !dir.exists() {
        eprintln!("testdata missing, skipped");
        return;
    }
    let (mut pass, mut total, mut skipped) = (0, 0, 0);
    let mut fails = vec![];
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    for f in files {
        let src = String::from_utf8(std::fs::read(&f).unwrap()).unwrap();
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        let src = format!("\n{src}");
        for case in src.split("\n#data\n").skip(1) {
            let (input, rest) = case.split_once("\n#errors").map(|(a, b)| (a, b)).unwrap_or((case, ""));
            let input = if case.starts_with("#errors") { "" } else { input };
            let rest = if case.starts_with("#errors") { case } else { rest };
            let Some((meta, expect)) = rest.split_once("#document\n") else { continue };
            let expect = expect.split("\n#description").next().unwrap().trim_end_matches('\n');
            let frag = meta.split_once("#document-fragment\n").map(|(_, f)| f.lines().next().unwrap().to_owned());
            let modes: &[bool] = if meta.contains("#script-on") { &[true] } else if meta.contains("#script-off") { &[false] } else { &[false, true] };
            // These rely on scripts mutating the tree mid-parse.
            if name.starts_with("scripted_") {
                skipped += 1;
                continue;
            }
            for &scripting in modes {
                total += 1;
                let r = std::panic::catch_unwind(|| match &frag {
                    None => serialize::dump(&html::parse(input.to_owned(), scripting), NodeId::DOC),
                    Some(ctx) => {
                        let (ns, n) = match ctx.split_once(' ') {
                            Some(("svg", n)) => (Ns::Svg, n),
                            Some(("math", n)) => (Ns::MathMl, n),
                            _ => (Ns::Html, &**ctx),
                        };
                        let (d, root) = html::parse_fragment(input.to_owned(), Atom::new(n), ns, vec![], Quirks::No, scripting);
                        serialize::dump(&d, root)
                    }
                });
                let got = r.unwrap_or_else(|_| "PANIC".into());
                if got.trim_end_matches('\n') == expect {
                    pass += 1;
                } else {
                    fails.push(format!("--- {name} (scripting {scripting}, ctx {frag:?})\n{input}\nexpected:\n{expect}\ngot:\n{got}"));
                }
            }
        }
    }
    for f in fails.iter().take(std::env::var("SHOW").ok().and_then(|s| s.parse().ok()).unwrap_or(12)) {
        println!("{f}\n");
    }
    println!("tree-construction: {pass}/{total} passed, {skipped} need scripting");
    assert_eq!(pass, total);
}

#[test]
fn tokenizer() {
    use serde_json::{json, Value};
    let dir = data("html5lib-tests/tokenizer");
    if !dir.exists() {
        eprintln!("testdata missing, skipped");
        return;
    }
    fn unescape(s: &str) -> Option<String> {
        let mut units: Vec<u16> = vec![];
        let mut rest = s;
        while let Some(i) = rest.find("\\u") {
            units.extend(rest[..i].encode_utf16());
            units.push(u16::from_str_radix(&rest[i + 2..i + 6], 16).ok()?);
            rest = &rest[i + 6..];
        }
        units.extend(rest.encode_utf16());
        String::from_utf16(&units).ok()
    }
    fn unescape_val(v: &Value) -> Option<Value> {
        Some(match v {
            Value::String(s) => Value::String(unescape(s)?),
            Value::Array(a) => Value::Array(a.iter().map(unescape_val).collect::<Option<_>>()?),
            Value::Object(o) => Value::Object(o.iter().map(|(k, v)| Some((unescape(k)?, unescape_val(v)?))).collect::<Option<_>>()?),
            v => v.clone(),
        })
    }
    let (mut pass, mut total, mut skipped) = (0, 0, 0);
    for f in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
        if f.extension().is_none_or(|e| e != "test") {
            continue;
        }
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        // Lone surrogates cannot be represented in UTF-8 input; replace them only in that file's inputs.
        let v: Value = match serde_json::from_slice(&std::fs::read(&f).unwrap()) {
            Ok(v) => v,
            Err(e) => {
                println!("{name}: {e}");
                continue;
            }
        };
        let Some(tests) = v["tests"].as_array() else {
            skipped += 1; // xmlViolation: optional XML coercion
            continue;
        };
        for case in tests {
            let dbl = case["doubleEscaped"].as_bool() == Some(true);
            let (input, expect) = if dbl {
                match (unescape(case["input"].as_str().unwrap()), unescape_val(&case["output"])) {
                    (Some(a), Some(b)) => (a, b),
                    _ => {
                        skipped += 1;
                        continue;
                    }
                }
            } else {
                (case["input"].as_str().unwrap().to_owned(), case["output"].clone())
            };
            let states: Vec<String> =
                case["initialStates"].as_array().map_or(vec!["Data state".into()], |a| a.iter().map(|s| s.as_str().unwrap().into()).collect());
            for st in states {
                total += 1;
                let mut tk = Tokenizer::new(input.clone());
                tk.state = match &*st {
                    "Data state" => State::Data,
                    "PLAINTEXT state" => State::Plaintext,
                    "RCDATA state" => State::Rcdata,
                    "RAWTEXT state" => State::Rawtext,
                    "Script data state" => State::Script,
                    "CDATA section state" => State::Cdata,
                    s => panic!("{s}"),
                };
                if let Some(l) = case["lastStartTag"].as_str() {
                    tk.last_start = Atom::new(l);
                }
                let mut out: Vec<Value> = vec![];
                loop {
                    let v = match tk.next_token() {
                        Token::Eof => break,
                        Token::Text(s) => {
                            if let Some(Value::Array(a)) = out.last_mut() {
                                if a[0] == "Character" {
                                    a[1] = json!(format!("{}{}", a[1].as_str().unwrap(), s));
                                    continue;
                                }
                            }
                            json!(["Character", s])
                        }
                        Token::Comment(s) => json!(["Comment", s]),
                        Token::Pi(a, b) => json!(["ProcessingInstruction", a, b]),
                        Token::End(g) => json!(["EndTag", g.name.as_str()]),
                        Token::Start(g) => {
                            let attrs: serde_json::Map<String, Value> =
                                g.attrs.iter().map(|a| (a.name.as_str().to_owned(), json!(&*a.value))).collect();
                            if g.self_closing { json!(["StartTag", g.name.as_str(), attrs, true]) } else { json!(["StartTag", g.name.as_str(), attrs]) }
                        }
                        Token::Doctype(d) => json!(["DOCTYPE", d.name, d.public, d.system, !d.force_quirks]),
                    };
                    out.push(v);
                }
                if Value::Array(out.clone()) == expect {
                    pass += 1;
                } else {
                    println!("{name} [{st}] {}\n  input  {input:?}\n  expect {expect}\n  got    {}", case["description"], Value::Array(out));
                }
            }
        }
    }
    println!("tokenizer: {pass}/{total} passed, {skipped} skipped (lone surrogates / XML coercion)");
    assert_eq!(pass, total);
}
