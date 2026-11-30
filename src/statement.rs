//! Turning a task page into a Markdown file (`problem.md`) that can be read in an editor.
//!
//! The page acrun already downloads for the samples is reused, so no extra request is made.
//! Math in `<var>` is TeX; common commands are replaced with plain symbols (`\leq` → `≤`).

use scraper::node::Node;
use scraper::{ElementRef, Html, Selector};

fn selector(css: &str) -> Selector {
    Selector::parse(css).expect("valid selector")
}

/// The statement as Markdown, or `None` when the page has no statement.
pub fn to_markdown(html: &str) -> Option<String> {
    let doc = Html::parse_document(html);
    let statement = doc.select(&selector("#task-statement")).next()?;
    // Newer pages have Japanese and English statements; use the Japanese one,
    // or the English one when there is no Japanese statement.
    let body = statement
        .select(&selector("span.lang-ja"))
        .next()
        .or_else(|| statement.select(&selector("span.lang-en")).next())
        .unwrap_or(statement);

    let mut out = String::new();
    if let Some(title) = doc.select(&selector("span.h2")).next() {
        let title = direct_text(title);
        if !title.is_empty() {
            out.push_str(&format!("# {title}\n\n"));
        }
    }
    let limits = doc
        .select(&selector("p"))
        .map(|p| collapse(&p.text().collect::<String>()))
        .find(|t| t.contains("実行時間制限") || t.contains("Time Limit"));
    if let Some(limits) = limits {
        out.push_str(&format!("{limits}\n\n"));
    }

    let mut blocks = Blocks::default();
    blocks.walk(body);
    out.push_str(&blocks.finish());
    let out = out.trim().to_string();
    (!out.is_empty()).then(|| out + "\n")
}

/// Text of an element without its child elements (`<span class="h2">A - Title <a>解説</a></span>`).
fn direct_text(element: ElementRef) -> String {
    let text: String = element
        .children()
        .filter_map(|c| c.value().as_text().map(|t| t.to_string()))
        .collect();
    collapse(&text)
}

/// Collapses HTML whitespace into single spaces.
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Default)]
struct Blocks {
    out: String,
}

impl Blocks {
    fn block(&mut self, text: &str) {
        let text = text.trim_end();
        if text.trim().is_empty() {
            return;
        }
        self.out.push_str(text);
        self.out.push_str("\n\n");
    }

    /// Block elements become blocks; runs of text and inline elements between them
    /// (`text <var>N</var> text`) become one paragraph.
    fn walk(&mut self, element: ElementRef) {
        let mut para = String::new();
        for child in element.children() {
            match ElementRef::wrap(child).filter(|e| is_block(e.value().name()) || has_blocks(*e)) {
                Some(el) => {
                    self.block(std::mem::take(&mut para).trim());
                    self.element(el);
                }
                None => push_inline(&mut para, child),
            }
        }
        self.block(para.trim());
    }

    fn element(&mut self, el: ElementRef) {
        match el.value().name() {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let text = inline(el);
                self.block(&format!("## {}", text.trim()));
            }
            "p" => self.block(inline(el).trim()),
            "pre" => {
                let text = if el.select(&selector("var")).next().is_some() {
                    // Input format: `<var>N</var> <var>A_1</var>`, keep the layout.
                    preformatted(el)
                } else {
                    el.text().collect::<String>()
                };
                let text = text.trim_matches('\n');
                self.block(&format!("```\n{text}\n```"));
            }
            "ul" | "ol" => {
                let ordered = el.value().name() == "ol";
                let items: Vec<String> = el
                    .children()
                    .filter_map(ElementRef::wrap)
                    .filter(|li| li.value().name() == "li")
                    .enumerate()
                    .map(|(i, li)| {
                        let mark = if ordered {
                            format!("{}.", i + 1)
                        } else {
                            "-".to_string()
                        };
                        format!("{mark} {}", inline(li).trim())
                    })
                    .collect();
                self.block(&items.join("\n"));
            }
            "table" => self.block(&table(el)),
            "summary" => self.block(&format!("**{}**", inline(el).trim())),
            "img" => self.block(&image(el)),
            "hr" | "script" | "style" | "button" => {}
            _ => self.walk(el),
        }
    }

    fn finish(self) -> String {
        self.out
    }
}

fn is_block(name: &str) -> bool {
    matches!(
        name,
        "h1" | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "p"
            | "pre"
            | "ul"
            | "ol"
            | "table"
            | "div"
            | "section"
            | "details"
            | "summary"
            | "blockquote"
            | "figure"
            | "hr"
            | "script"
            | "style"
            | "button"
    )
}

/// An inline element (`<span>`) that wraps paragraphs or headings is walked as a
/// container, not flattened into one line.
fn has_blocks(el: ElementRef) -> bool {
    el.descendants()
        .skip(1)
        .filter_map(ElementRef::wrap)
        .any(|e| is_block(e.value().name()))
}

/// Inline content of a paragraph, list item or heading.
fn inline(el: ElementRef) -> String {
    let mut out = String::new();
    for child in el.children() {
        push_inline(&mut out, child);
    }
    out
}

fn push_inline(out: &mut String, child: ego_tree::NodeRef<Node>) {
    {
        match child.value() {
            Node::Text(text) => {
                let collapsed = collapse(text);
                if text.starts_with(char::is_whitespace)
                    && !out.is_empty()
                    && !out.ends_with([' ', '\n'])
                {
                    out.push(' ');
                }
                out.push_str(&collapsed);
                if text.ends_with(char::is_whitespace) && !collapsed.is_empty() {
                    out.push(' ');
                }
            }
            Node::Element(_) => {
                let Some(e) = ElementRef::wrap(child) else {
                    return;
                };
                match e.value().name() {
                    "var" => out.push_str(&tex_to_text(&e.text().collect::<String>())),
                    "strong" | "b" => out.push_str(&format!("**{}**", inline(e).trim())),
                    "code" => out.push_str(&format!("`{}`", e.text().collect::<String>())),
                    "br" => out.push('\n'),
                    "img" => out.push_str(&image(e)),
                    "ul" | "ol" => {
                        let mut nested = Blocks::default();
                        nested.element(e);
                        out.push('\n');
                        out.push_str(nested.finish().trim_end());
                    }
                    _ => out.push_str(&inline(e)),
                }
            }
            _ => {}
        }
    }
}

/// Text of a `<pre>` with `<var>` contents converted, keeping line breaks and spaces.
fn preformatted(el: ElementRef) -> String {
    let mut out = String::new();
    for child in el.children() {
        match child.value() {
            Node::Text(text) => out.push_str(text),
            Node::Element(_) => {
                if let Some(e) = ElementRef::wrap(child) {
                    if e.value().name() == "var" {
                        out.push_str(&tex_to_text(&e.text().collect::<String>()));
                    } else {
                        out.push_str(&preformatted(e));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn image(el: ElementRef) -> String {
    let src = el.value().attr("src").unwrap_or_default();
    let src = if src.starts_with('/') {
        format!("{}{src}", crate::atcoder::BASE_URL)
    } else {
        src.to_string()
    };
    format!("![]({src})")
}

fn table(el: ElementRef) -> String {
    let rows: Vec<Vec<String>> = el
        .select(&selector("tr"))
        .map(|tr| {
            tr.children()
                .filter_map(ElementRef::wrap)
                .filter(|c| matches!(c.value().name(), "td" | "th"))
                .map(|c| inline(c).trim().replace('|', "\\|"))
                .collect()
        })
        .filter(|r: &Vec<String>| !r.is_empty())
        .collect();
    let Some(first) = rows.first() else {
        return String::new();
    };
    let mut out = format!("| {} |\n", first.join(" | "));
    out.push_str(&format!("|{}\n", " --- |".repeat(first.len())));
    for row in &rows[1..] {
        out.push_str(&format!("| {} |\n", row.join(" | ")));
    }
    out
}

const MAX_DEPTH: usize = 64;

/// Replaces common TeX in AtCoder's `<var>` with plain text: `1 \leq N \leq 10^{5}` → `1 ≤ N ≤ 10^5`.
pub fn tex_to_text(tex: &str) -> String {
    let chars: Vec<char> = tex.chars().collect();
    let mut i = 0;
    let out = convert(&chars, &mut i, false, 0);
    collapse(&out)
}

/// Converts until the end, or until the closing `}` of a group when `in_group`.
fn convert(chars: &[char], i: &mut usize, in_group: bool, depth: usize) -> String {
    let mut out = String::new();
    // Deeply nested braces would overflow the stack; past this depth they are ignored.
    if depth > MAX_DEPTH {
        return out;
    }
    while *i < chars.len() {
        let c = chars[*i];
        *i += 1;
        match c {
            '}' if in_group => return out,
            '{' => out.push_str(&convert(chars, i, true, depth + 1)),
            '}' => {}
            '^' | '_' => {
                let arg = argument(chars, i, depth);
                if arg.chars().all(char::is_alphanumeric) {
                    out.push(c);
                    out.push_str(&arg);
                } else {
                    out.push_str(&format!("{c}({arg})"));
                }
            }
            '\\' => out.push_str(&command(chars, i, depth)),
            '~' => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}

/// One argument: a `{group}`, a `\command`, or a single character.
fn argument(chars: &[char], i: &mut usize, depth: usize) -> String {
    while *i < chars.len() && chars[*i] == ' ' {
        *i += 1;
    }
    match chars.get(*i) {
        Some('{') => {
            *i += 1;
            convert(chars, i, true, depth + 1)
        }
        Some('\\') => {
            *i += 1;
            command(chars, i, depth)
        }
        Some(&c) => {
            *i += 1;
            c.to_string()
        }
        None => String::new(),
    }
}

fn command(chars: &[char], i: &mut usize, depth: usize) -> String {
    let start = *i;
    while *i < chars.len() && chars[*i].is_ascii_alphabetic() {
        *i += 1;
    }
    if *i == start {
        // A symbol: `\{`, `\,`, `\ `, `\\`.
        let Some(&c) = chars.get(*i) else {
            return String::new();
        };
        *i += 1;
        return match c {
            ',' | ' ' | ';' | ':' => " ".into(),
            '!' => String::new(),
            '\\' => "\n".into(),
            c => c.to_string(),
        };
    }
    let name: String = chars[start..*i].iter().collect();
    let symbol = match name.as_str() {
        "leq" | "le" | "leqq" | "leqslant" => " ≤ ",
        "geq" | "ge" | "geqq" | "geqslant" => " ≥ ",
        "neq" | "ne" => " ≠ ",
        "lt" => "<",
        "gt" => ">",
        "times" => "×",
        "cdot" => "·",
        "div" => "÷",
        "pm" => "±",
        "ldots" | "dots" | "cdots" | "dotsc" | "dotsb" => "…",
        "vdots" => "⋮",
        "ddots" => "⋱",
        "lbrace" => "{",
        "rbrace" => "}",
        "langle" => "⟨",
        "rangle" => "⟩",
        "lfloor" => "⌊",
        "rfloor" => "⌋",
        "lceil" => "⌈",
        "rceil" => "⌉",
        "lvert" | "rvert" | "vert" | "mid" => "|",
        "to" | "rightarrow" => "→",
        "leftarrow" => "←",
        "Rightarrow" | "implies" => "⇒",
        "infty" => "∞",
        "sum" => "Σ",
        "prod" => "Π",
        "in" => "∈",
        "notin" => "∉",
        "subset" => "⊂",
        "subseteq" => "⊆",
        "cup" => "∪",
        "cap" => "∩",
        "emptyset" => "∅",
        "land" | "wedge" => "∧",
        "lor" | "vee" => "∨",
        "oplus" => "⊕",
        "equiv" => " ≡ ",
        "approx" => "≈",
        "circ" => "∘",
        "prime" => "′",
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" | "varepsilon" => "ε",
        "lambda" => "λ",
        "mu" => "μ",
        "pi" => "π",
        "sigma" => "σ",
        "theta" => "θ",
        "omega" => "ω",
        "quad" | "qquad" => " ",
        "bmod" | "mod" | "pmod" => " mod ",
        "max" | "min" | "log" | "gcd" | "lcm" | "sin" | "cos" | "tan" | "exp" | "ln" => {
            return name;
        }
        "frac" | "dfrac" | "tfrac" => {
            let num = argument(chars, i, depth);
            let den = argument(chars, i, depth);
            return format!("{}/{}", wrap(&num), wrap(&den));
        }
        "sqrt" => return format!("√{}", wrap(&argument(chars, i, depth))),
        "binom" => {
            let n = argument(chars, i, depth);
            let k = argument(chars, i, depth);
            return format!("C({n}, {k})");
        }
        "overline" | "bar" => return format!("{}̄", argument(chars, i, depth)),
        // Formatting commands: keep the content.
        "mathrm" | "text" | "textrm" | "mathbf" | "textbf" | "mathit" | "texttt" | "mathtt"
        | "mathsf" | "operatorname" | "mathcal" | "mathbb" | "boldsymbol" => {
            return argument(chars, i, depth);
        }
        // Spacing and sizing commands without content.
        "left" | "right" | "displaystyle" | "textstyle" | "big" | "Big" | "bigg" | "Bigg"
        | "bigl" | "bigr" | "Bigl" | "Bigr" | "limits" | "nolimits" => "",
        _ => return name,
    };
    symbol.to_string()
}

/// Wraps in parentheses unless the text is a single token.
fn wrap(text: &str) -> String {
    if text.chars().all(|c| c.is_alphanumeric()) {
        text.to_string()
    } else {
        format!("({text})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_deeply_nested_and_broken_tex() {
        let deep = "{".repeat(200_000) + "x" + &"}".repeat(200_000);
        assert_eq!(tex_to_text(&deep), "x");
        for broken in [r"\frac", r"x^", "}}{", r"\", r"\sqrt", r"\left\{"] {
            let _ = tex_to_text(broken);
        }
    }

    #[test]
    fn converts_common_tex() {
        assert_eq!(tex_to_text(r"1 \leq A, B \leq 2025"), "1 ≤ A, B ≤ 2025");
        assert_eq!(
            tex_to_text(r"1 \le N \le 2 \times 10^5"),
            "1 ≤ N ≤ 2 × 10^5"
        );
        assert_eq!(tex_to_text(r"10^{18}"), "10^18");
        assert_eq!(tex_to_text(r"2^{N-1}"), "2^(N-1)");
        assert_eq!(tex_to_text(r"A_1, A_2, \ldots, A_N"), "A_1, A_2, …, A_N");
        assert_eq!(tex_to_text(r"A_{i,j}"), "A_(i,j)");
        assert_eq!(tex_to_text(r"\frac{N}{2}"), "N/2");
        assert_eq!(tex_to_text(r"\frac{N+1}{2}"), "(N+1)/2");
        assert_eq!(tex_to_text(r"\mathrm{Yes}"), "Yes");
        assert_eq!(tex_to_text(r"\lbrace 1, 2 \rbrace"), "{ 1, 2 }");
        assert_eq!(tex_to_text(r"x \bmod 998244353"), "x mod 998244353");
        assert_eq!(tex_to_text(r"\left( A + B \right)^2"), "( A + B )^2");
    }

    const PAGE: &str = r#"<html><head><title>A - Happy New Year 2025</title></head><body>
<span class="h2">A - Happy New Year 2025 <a class="btn" href="/x">解説</a></span>
<p>実行時間制限: 2 sec / メモリ制限: 1024 MiB</p>
<div id="task-statement"><span class="lang">
<span class="lang-ja">
<p>配点 : <var>100</var> 点</p>
<div class="part"><section><h3>問題文</h3><p>正整数 <var>A,B</var> が与えられます。</p>
<p><var>A+B</var> の二乗を出力してください。</p></section></div>
<div class="part"><section><h3>制約</h3><ul>
<li><var>1 \leq A,B \leq 2025</var></li>
<li>入力は全て整数</li></ul></section></div>
<hr />
<div class="io-style"><div class="part"><section><h3>入力</h3><p>入力は以下の形式で標準入力から与えられる。</p>
<pre><var>A</var> <var>B</var>
</pre></section></div></div>
<div class="part"><section><h3>入力例 1</h3><pre>20 25
</pre></section></div>
<div class="part"><section><h3>出力例 1</h3><pre>2025
</pre><p><var>(20+25)^2=2025</var> です。</p></section></div>
</span>
<span class="lang-en"><p>Score : <var>100</var> points</p></span>
</span></div></body></html>"#;

    #[test]
    fn converts_a_task_page() {
        let md = to_markdown(PAGE).unwrap();
        let expected = "# A - Happy New Year 2025

実行時間制限: 2 sec / メモリ制限: 1024 MiB

配点 : 100 点

## 問題文

正整数 A,B が与えられます。

A+B の二乗を出力してください。

## 制約

- 1 ≤ A,B ≤ 2025
- 入力は全て整数

## 入力

入力は以下の形式で標準入力から与えられる。

```
A B
```

## 入力例 1

```
20 25
```

## 出力例 1

```
2025
```

(20+25)^2=2025 です。
";
        assert_eq!(md, expected);
    }

    #[test]
    fn keeps_the_structure_of_an_english_only_statement() {
        let html = r#"<div id="task-statement"><span class="lang"><span class="lang-en">
<div class="part"><section><h3>Problem</h3><p>Hello <var>N</var>.</p></section></div>
<div class="part"><section><h3>Sample Input 1</h3><pre>1 2
</pre></section></div>
</span></span></div>"#;
        let md = to_markdown(html).unwrap();
        assert_eq!(
            md,
            "## Problem\n\nHello N.\n\n## Sample Input 1\n\n```\n1 2\n```\n"
        );
    }

    #[test]
    fn returns_none_without_a_statement() {
        assert_eq!(to_markdown("<html><body><p>404</p></body></html>"), None);
    }

    #[test]
    fn renders_tables_and_images() {
        let html = r#"<div id="task-statement"><table><tr><th>a</th><th>b</th></tr><tr><td>1</td><td>2</td></tr></table>
<img src="/img/x.png"></div>"#;
        let md = to_markdown(html).unwrap();
        assert!(md.contains("| a | b |\n| --- | --- |\n| 1 | 2 |"), "{md}");
        assert!(md.contains("![](https://atcoder.jp/img/x.png)"), "{md}");
    }
}
