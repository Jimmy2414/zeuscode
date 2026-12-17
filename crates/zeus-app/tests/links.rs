use zeus_app::model::links::url_at;

#[test]
fn finds_the_url_under_the_column() {
    let l = "  - Local:         http://localhost:3918";
    let start = l.find("http").unwrap();
    assert_eq!(url_at(l, start), Some("http://localhost:3918".into()));
    assert_eq!(url_at(l, l.chars().count() - 1), Some("http://localhost:3918".into()));
    assert_eq!(url_at(l, 3), None);
}

#[test]
fn trailing_punctuation_and_quotes_are_not_part_of_it() {
    let l = "abrí (https://example.com/a?b=1), listo.";
    let at = l.find("example").unwrap();
    assert_eq!(url_at(l, at), Some("https://example.com/a?b=1".into()));
    let q = "url: \"http://localhost:5173/\".";
    assert_eq!(url_at(q, q.find("local").unwrap()), Some("http://localhost:5173/".into()));
}

#[test]
fn bare_localhost_gets_http() {
    let l = "ready on localhost:3000 ok";
    assert_eq!(url_at(l, l.find("3000").unwrap()), Some("http://localhost:3000".into()));
    let v = "server at 127.0.0.1:8080/api";
    assert_eq!(url_at(v, v.find("8080").unwrap()), Some("http://127.0.0.1:8080/api".into()));
}

#[test]
fn columns_count_chars_not_bytes() {
    // "➜" is 3 bytes: the column is a char index, like a terminal cell.
    let l = "➜  Local:   http://localhost:5173/";
    let col = l.chars().position(|c| c == 'h').unwrap();
    assert_eq!(url_at(l, col), Some("http://localhost:5173/".into()));
}

#[test]
fn plain_words_are_not_links() {
    assert_eq!(url_at("GET / 200 in 443ms", 4), None);
    assert_eq!(url_at("", 0), None);
    assert_eq!(url_at("http", 10), None);
}

#[test]
fn link_range_gives_the_columns_to_underline() {
    use zeus_app::model::links::link_at;
    let l = "  - Local:   http://localhost:3918";
    let start = l.find("http").unwrap();
    let (cols, url) = link_at(l, start + 3).unwrap();
    assert_eq!(url, "http://localhost:3918");
    assert_eq!(cols, start..l.chars().count());
    // Trailing punctuation is not underlined either.
    let p = "ver (http://x.dev).";
    let (cols, _) = link_at(p, 6).unwrap();
    assert_eq!(cols, 5..17);
    // A bare localhost: the underline covers what is written, not the added `http://`.
    let b = "on localhost:3000 ok";
    assert_eq!(link_at(b, 5).unwrap().0, 3..17);
}
