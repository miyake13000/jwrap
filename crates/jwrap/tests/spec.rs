//! Tests for the requirements in docs/requirements.md.

use jwrap::edit::{auto_wrap, newline};
use jwrap::*;

fn rules() -> Rules {
    Rules::new(Config::default()).unwrap()
}

fn rules_with(f: impl FnOnce(&mut Config)) -> Rules {
    let mut c = Config::default();
    f(&mut c);
    Rules::new(c).unwrap()
}

fn lines(s: &str) -> Vec<String> {
    s.lines().map(str::to_string).collect()
}

fn width(r: &Rules, s: &str) -> usize {
    r.str_width(s)
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn format_all(r: &Rules, s: &str) -> Vec<String> {
    let l = lines(s);
    let n = l.len();
    format_range(&l, 0, n, None, r).lines
}

/// The text with line breaks removed (to check that rejoining does not change the text)
fn squash(ls: &[String]) -> String {
    ls.iter().map(|l| l.trim()).collect::<Vec<_>>().join("")
}

// ---- regression: the minutes fixture ----

#[test]
fn minutes_golden() {
    let r = rules();
    let got = format_all(&r, &fixture("minutes.txt"));
    let want = lines(&fixture("minutes.formatted.txt"));
    assert_eq!(got, want);
}

#[test]
fn minutes_idempotent_and_lint_clean() {
    let r = rules();
    let once = format_all(&r, &fixture("minutes.txt"));
    let twice = format_range(&once, 0, once.len(), None, &r).lines;
    assert_eq!(
        once, twice,
        "N2: formatting the result again changes nothing"
    );
    assert!(lint(&once, &r).is_empty(), "the result passes lint");
}

// ---- R1/R2: width and kinsoku ----

#[test]
fn width_counts_fullwidth_as_two() {
    let r = rules();
    assert_eq!(width(&r, "あいう"), 6);
    assert_eq!(width(&r, "abc"), 3);
    assert_eq!(width(&r, "※○…"), 6, "ambiguous characters are width 2");
    let r1 = rules_with(|c| c.ambiwidth = 1);
    assert_eq!(width(&r1, "※○…"), 3);
}

#[test]
fn lines_fit_in_width() {
    let r = rules_with(|c| c.width = 20);
    let out = format_all(
        &r,
        "あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほ",
    );
    assert_eq!(
        out,
        vec![
            "あいうえおかきくけこ",
            "さしすせそたちつてと",
            "なにぬねのはひふへほ"
        ]
    );
}

#[test]
fn hang_punctuation_over_width() {
    let r = rules_with(|c| c.width = 20);
    let out = format_all(&r, "あいうえおかきくけこ。さしすせそ");
    assert_eq!(
        out,
        vec!["あいうえおかきくけこ。", "さしすせそ"],
        "句読点は 21〜22 桁目にぶら下げる"
    );
    assert!(lint(&out, &r).is_empty());
}

#[test]
fn hang_off_pushes_out() {
    let r = rules_with(|c| {
        c.width = 20;
        c.hang = Hang::Off;
    });
    let out = format_all(&r, "あいうえおかきくけこ。さしすせそ");
    assert_eq!(
        out,
        vec!["あいうえおかきくけ", "こ。さしすせそ"],
        "追い出し"
    );
}

#[test]
fn no_small_kana_or_long_vowel_at_line_start() {
    let r = rules_with(|c| c.width = 10);
    for s in ["あいうえおっか", "あいうえおーか", "あいうえお」か"] {
        let out = format_all(&r, s);
        let second = out[1].chars().next().unwrap();
        assert!(!r.is_start_forbidden(second), "{s} → {out:?}");
        assert!(out.iter().all(|l| width(&r, l) <= 10), "{s} → {out:?}");
    }
}

#[test]
fn closing_bracket_after_period_is_pushed_out() {
    let r = rules_with(|c| c.width = 10);
    // 「。」 followed by 「」」 cannot hang, so both move to the next line
    let out = format_all(&r, "「あいうえ。」かきく");
    assert_eq!(out, vec!["「あいう", "え。」かき", "く"]);
}

#[test]
fn no_break_after_opening_bracket() {
    let r = rules_with(|c| c.width = 10);
    let out = format_all(&r, "あいうえ（おかき）");
    assert!(!out[0].ends_with('（'), "{out:?}");
}

// ---- R3/R4: alphanumerics ----

#[test]
fn ascii_words_are_not_split() {
    let r = rules_with(|c| c.width = 20);
    let out = format_all(&r, "これはCatalogV2026の論文です");
    assert_eq!(out, vec!["これはCatalogV2026の", "論文です"]);
}

#[test]
fn english_breaks_at_spaces_and_rejoins_with_space() {
    let r = rules_with(|c| c.width = 22);
    let src = "(a) This is a long English sentence.";
    let out = format_all(&r, src);
    assert_eq!(out, vec!["(a) This is a long", "    English sentence."]);
    let again = format_range(&out, 0, out.len(), None, &rules()).lines;
    assert_eq!(
        again,
        vec![src],
        "restoring the width restores the single line"
    );
}

#[test]
fn long_url_gets_its_own_line() {
    let r = rules_with(|c| c.width = 30);
    let out = format_all(
        &r,
        "詳細は https://example.com/a/very/long/path/name.html をご覧ください．",
    );
    assert_eq!(
        out,
        vec![
            "詳細は",
            "https://example.com/a/very/long/path/name.html",
            "をご覧ください．"
        ]
    );
    let d = lint(&out, &r);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].code, Code::Width);
}

#[test]
fn space_between_japanese_and_ascii_is_kept() {
    let r = rules_with(|c| c.width = 24);
    let out = format_all(&r, "これは進捗報告資料 No.20 の説明です");
    assert_eq!(
        squash(&out),
        "これは進捗報告資料 No.20 の説明です",
        "{out:?}"
    );
}

// ---- R5-R8: indentation ----

#[test]
fn hanging_indent_from_markers() {
    let r = rules_with(|c| c.width = 30);
    let out = format_all(
        &r,
        "   (A) 現状の予約システムでは，空き状況の確認に時間がかかり利用者が待たされる",
    );
    for l in &out[1..] {
        assert!(
            l.starts_with("       ") && !l.starts_with("        "),
            "{out:?}"
        );
    }
}

#[test]
fn nested_markers_align_to_inner_body() {
    let r = rules_with(|c| c.width = 40);
    let out = format_all(
        &r,
        "<資料> No.123-45 蔵書検索を全文検索エンジンへ移行する際の表記ゆれ",
    );
    assert_eq!(out[1].len() - out[1].trim_start().len(), 17, "{out:?}");
}

#[test]
fn marker_without_space() {
    let r = rules_with(|c| c.width = 20);
    let out = format_all(&r, "1.議論内容についてのまとめと今後の方針");
    assert!(
        out[1].starts_with("  ") && !out[1].starts_with("   "),
        "{out:?}"
    );
}

#[test]
fn existing_second_line_indent_is_kept() {
    // R6: keep a second-line indent shallower than the marker
    let r = rules_with(|c| c.width = 20);
    let src = "(a) あいうえおかきくけこさしすせそ\n  たちつてとなにぬねの";
    let out = format_all(&r, src);
    assert!(
        out[1..]
            .iter()
            .all(|l| l.starts_with("  ") && !l.starts_with("   ")),
        "{out:?}"
    );
}

#[test]
fn fullwidth_indent_is_normalized() {
    let r = rules();
    let out = format_all(&r, "　　(a) 利用者は\n        の要望について");
    assert_eq!(out, vec!["    (a) 利用者はの要望について"]);
}

#[test]
fn quoted_text_keeps_quote_marks() {
    let r = rules_with(|c| c.width = 20);
    let out = format_all(&r, "> あいうえおかきくけこさしすせそたちつてと");
    assert!(out.iter().all(|l| l.starts_with("> ")), "{out:?}");
    assert!(out.len() > 1);
}

#[test]
fn continuation_never_starts_with_marker() {
    let r = rules_with(|c| c.width = 16);
    let out = format_all(&r, "あいうえおかき(1)くけこ");
    let again = format_range(&out, 0, out.len(), None, &r).lines;
    assert_eq!(out, again, "{out:?}");
}

// ---- §2.6: paragraph boundaries ----

#[test]
fn paragraphs_are_separated() {
    let r = rules();
    let src = "(a) あいう\n    えお\n(b) かきく\n\nさしす\n          (右寄せ)\n";
    let out = format_all(&r, src);
    assert_eq!(
        out,
        vec![
            "(a) あいうえお",
            "(b) かきく",
            "",
            "さしす",
            "          (右寄せ)"
        ]
    );
}

// ---- notes (R10) ----

/// `left` followed by `note`, padded so that the note ends at the width
fn aligned(r: &Rules, left: &str, note: &str) -> String {
    let pad = r.width() - r.str_width(left) - r.str_width(note);
    assert!(pad >= 2);
    format!("{left}{}{note}", " ".repeat(pad))
}

#[test]
fn double_space_not_at_edge_is_ordinary_text() {
    // two spaces not followed by text ending at the width are ordinary text: kept, joined and wrapped
    let r = rules();
    let src = "106. 夜間の一括処理で通知メールが重複して送られる原\n     因を調査する．     (No.10-04:鈴木)";
    let out = format_all(&r, src);
    assert_eq!(
        out,
        vec![
            "106. 夜間の一括処理で通知メールが重複して送られる原因を調査す",
            "     る．     (No.10-04:鈴木)"
        ]
    );
}

#[test]
fn note_moves_up_when_it_fits_on_last_line() {
    let r = rules_with(|c| c.width = 40);
    let src = format!(
        "(1) 予約画面の表示が遅くなる問題の調査に\n    ついて\n{}",
        aligned(&r, "", "(資料1) [林]")
    );
    let out = format_all(&r, &src);
    assert_eq!(
        out,
        vec![
            "(1) 予約画面の表示が遅くなる問題の調査に".to_string(),
            aligned(&r, "    ついて", "(資料1) [林]"),
        ]
    );
    assert_eq!(format_all(&r, &out.join("\n")), out);
}

#[test]
fn note_goes_to_own_line_when_body_is_full() {
    let r = rules_with(|c| c.width = 40);
    let src = aligned(&r, "(1) 予約画面の表示", "(資料1) [林]");
    let o = auto_wrap(
        &lines(&src.replacen("表示", "表示が遅くなる問題", 1)),
        Cursor {
            line: 0,
            col: "(1) 予約画面の表示が遅くなる問題".len(),
        },
        Some(&src),
        &r,
    );
    assert_eq!(
        o.lines,
        vec![
            "(1) 予約画面の表示が遅くなる問題".to_string(),
            aligned(&r, "", "(資料1) [林]"),
        ]
    );
    // deleting back to the original length moves the note back up
    let before = o.lines[0].clone();
    let mut now = o.lines.clone();
    now[0] = "(1) 予約画面の表示".to_string();
    let o2 = auto_wrap(
        &now,
        Cursor {
            line: 0,
            col: now[0].len(),
        },
        Some(&before),
        &r,
    );
    assert_eq!(o2.lines, vec![src]);
}

#[test]
fn note_stays_at_edge_while_typing_in_body() {
    let r = rules_with(|c| c.width = 40);
    let src = aligned(&r, "(1) 議事録", "(資料1) [林]");
    let typed = src.replacen("議事録", "議事録の確認", 1);
    let col = "(1) 議事録の確認".len();
    let o = auto_wrap(&lines(&typed), Cursor { line: 0, col }, Some(&src), &r);
    assert_eq!(
        o.lines,
        vec![aligned(&r, "(1) 議事録の確認", "(資料1) [林]")]
    );
    assert_eq!(o.cursor, Some(Cursor { line: 0, col }));
    // the note stays at the edge when deleting too
    let o = auto_wrap(
        &lines("(1) 議事  (資料1) [林]"),
        Cursor { line: 0, col: 10 },
        Some(&src),
        &r,
    );
    assert_eq!(o.lines, vec![aligned(&r, "(1) 議事", "(資料1) [林]")]);
}

#[test]
fn cursor_in_note_is_tracked() {
    let r = rules_with(|c| c.width = 40);
    let src = format!("(1) 議事録の\n{}", aligned(&r, "    確認", "(資料1) [林]"));
    let l = lines(&src);
    let col = l[1].len() - "[林]".len();
    let o = format_range(&l, 0, 2, Some(Cursor { line: 1, col }), &r);
    let line = &o.lines[0];
    assert_eq!(line, &aligned(&r, "(1) 議事録の確認", "(資料1) [林]"));
    assert_eq!(
        o.cursor,
        Some(Cursor {
            line: 0,
            col: line.len() - "[林]".len()
        })
    );
}

#[test]
fn newline_in_note_line_keeps_note_at_end() {
    let r = rules_with(|c| c.width = 40);
    let src = aligned(&r, "(1) 議事録の確認", "(資料1) [林]");
    // break in the middle of the body: the note goes to the end of the new line
    let o = newline(
        &lines(&src),
        Cursor {
            line: 0,
            col: "(1) 議事録".len(),
        },
        &r,
    );
    assert_eq!(
        o.lines,
        vec![
            "(1) 議事録".to_string(),
            aligned(&r, "    の確認", "(資料1) [林]")
        ]
    );
    assert_eq!(o.cursor, Some(Cursor { line: 1, col: 4 }));
    // break at the end of the body (or in the gap): keep the note line and open a line for the next item
    for col in ["(1) 議事録の確認".len(), "(1) 議事録の確認 ".len()] {
        let o = newline(&lines(&src), Cursor { line: 0, col }, &r);
        assert_eq!(o.lines, vec![src.clone(), String::new()]);
        assert_eq!(o.cursor, Some(Cursor { line: 1, col: 0 }));
    }
}

#[test]
fn newline_before_lone_note_opens_line_below_note() {
    let r = rules_with(|c| c.width = 40);
    let note = aligned(&r, "", "(資料1) [林]");
    let src = format!("  (A) 予約画面の表示が遅くなる問題の調査\n{note}");
    let col = lines(&src)[0].len();
    let o = newline(&lines(&src), Cursor { line: 0, col }, &r);
    assert_eq!(
        o.lines,
        vec![lines(&src)[0].clone(), note, "  ".to_string()]
    );
    assert_eq!(o.cursor, Some(Cursor { line: 2, col: 2 }));
}

#[test]
fn double_space_after_marker_is_kept() {
    let r = rules();
    let out = format_all(&r, "107.  /var/log以下の\n      ログを見直す．");
    assert_eq!(out, vec!["107.  /var/log以下のログを見直す．"]);
}

// ---- O2: manual line breaks ----

#[test]
fn newline_reflows_rest_of_paragraph() {
    let r = rules_with(|c| c.width = 24);
    let src =
        lines("(a) あいうえおかきくけこ\n    さしすせそたちつてと\n    なにぬねの\n(b) まみむめも");
    // break before 「か」
    let col = src[0].find('か').unwrap();
    let o = newline(&src, Cursor { line: 0, col }, &r);
    assert_eq!(
        o.lines,
        vec![
            "(a) あいうえお",
            "    かきくけこさしすせそ",
            "    たちつてとなにぬねの",
            "(b) まみむめも"
        ]
    );
    assert_eq!(o.cursor, Some(Cursor { line: 1, col: 4 }));
}

#[test]
fn newline_at_end_of_paragraph_uses_item_indent() {
    let r = rules();
    let src = lines("  (a) あいう\n      えお");
    let o = newline(
        &src,
        Cursor {
            line: 1,
            col: src[1].len(),
        },
        &r,
    );
    assert_eq!(o.lines, vec!["  (a) あいう", "      えお", "  "]);
    assert_eq!(o.cursor, Some(Cursor { line: 2, col: 2 }));
}

#[test]
fn newline_in_middle_line_end_uses_hang() {
    let r = rules();
    let src = lines("  (a) あいう\n      えお");
    let o = newline(
        &src,
        Cursor {
            line: 0,
            col: src[0].len(),
        },
        &r,
    );
    assert_eq!(o.lines, vec!["  (a) あいう", "      ", "      えお"]);
}

#[test]
fn newline_does_not_touch_next_paragraph() {
    let r = rules_with(|c| c.width = 24);
    let src = lines("(a) あいうえおかきくけこ\n(b) さしすせそたちつてと\n    なにぬ");
    let col = src[0].find('か').unwrap();
    let o = newline(&src, Cursor { line: 0, col }, &r);
    assert_eq!(&o.lines[2..], &src[1..]);
}

// ---- O3: automatic wrapping while typing ----

#[test]
fn auto_wrap_reflows_when_over_width() {
    let r = rules_with(|c| c.width = 20);
    let src = lines("(a) あいうえおかきくけこさ\n    しすせそ");
    let col = src[0].len();
    let o = auto_wrap(&src, Cursor { line: 0, col }, None, &r);
    assert_eq!(o.lines, vec!["(a) あいうえおかきく", "    けこさしすせそ"]);
    // the cursor (after 「さ」) follows 「さ」 to the second line
    let c = o.cursor.unwrap();
    assert_eq!(c.line, 1);
    assert_eq!(&o.lines[1][..c.col], "    けこさ");
}

#[test]
fn auto_wrap_noop_within_width() {
    let r = rules();
    let src = lines("(a) あいう\n    えお");
    let o = auto_wrap(&src, Cursor { line: 0, col: 3 }, None, &r);
    assert_eq!(
        o.lines, src,
        "幅を超えていなければ何もしない（手動改行を壊さない）"
    );
}

#[test]
fn reflow_keeps_lines_before_cursor_line() {
    let r = rules_with(|c| c.width = 20);
    let src = lines("(a) あいう\n    えおかきくけこさしすせそたちつ\n    てと");
    let o = reflow_from(&src, 1, None, &r);
    assert_eq!(o.lines[0], "(a) あいう", "カーソル行より前は動かさない");
}

// ---- O5: right alignment ----

#[test]
fn align_right_same_line() {
    let r = rules();
    let src = lines("(1) 第11回予約システム勉強会議事録 (資料No.12-01) [林]");
    let col = src[0].find("(資料").unwrap();
    let o = align_right(&src, 0, col, None, &r);
    assert_eq!(o.lines.len(), 1);
    assert_eq!(width(&r, &o.lines[0]), 70);
    assert!(o.lines[0].ends_with("(資料No.12-01) [林]"));
    // idempotent
    let col2 = o.lines[0].find("(資料").unwrap();
    assert_eq!(align_right(&o.lines, 0, col2, None, &r).lines, o.lines);
    // formatting keeps it intact
    assert_eq!(format_all(&r, &o.lines.join("\n")), o.lines);
}

#[test]
fn align_right_moves_to_next_line_when_full() {
    let r = rules();
    let src = lines("(2) 受付開始の直後に予約画面の表示が遅くなる問題の調査 (資料No.12-02) [鈴木]");
    let col = src[0].find("(資料").unwrap();
    let o = align_right(&src, 0, col, None, &r);
    assert_eq!(
        o.lines[0],
        "(2) 受付開始の直後に予約画面の表示が遅くなる問題の調査"
    );
    assert_eq!(width(&r, &o.lines[1]), 70);
    assert!(o.lines[1].trim_start() == "(資料No.12-02) [鈴木]");
}

#[test]
fn align_right_selection_in_middle() {
    let r = rules_with(|c| c.width = 30);
    let src = lines("あいう（林）えお");
    let s = src[0].find('（').unwrap();
    let e = src[0].find('え').unwrap();
    let o = align_right(&src, 0, s, Some(e), &r);
    assert_eq!(
        o.lines,
        vec![format!("あいう えお{}（林）", " ".repeat(30 - 11 - 6))]
    );
}

// ---- O4: lint ----

#[test]
fn lint_reports_width_and_kinsoku() {
    let r = rules_with(|c| c.width = 10);
    let d = lint(&lines("あいうえおかき\n」あいう\nあいう（"), &r);
    let codes: Vec<_> = d.iter().map(|d| (d.line, d.code)).collect();
    assert_eq!(
        codes,
        vec![(0, Code::Width), (1, Code::LineStart), (2, Code::LineEnd)]
    );
}

#[test]
fn lint_allows_hanging_punctuation() {
    let r = rules_with(|c| c.width = 10);
    assert!(lint(&lines("あいうえお，"), &r).is_empty());
    assert_eq!(lint(&lines("あいうえおか，"), &r).len(), 1);
}

// ---- O1: formatting a range ----

#[test]
fn format_range_leaves_outside_untouched() {
    let r = rules();
    let src = lines("署名1\n署名2\n(a) あいう\n    えお");
    let o = format_range(&src, 2, 4, None, &r);
    assert_eq!(o.lines, vec!["署名1", "署名2", "(a) あいうえお"]);
}

#[test]
fn reflow_keeps_space_typed_before_cursor() {
    // spaces typed at the end of a line are not removed by the reflow
    let r = rules_with(|c| c.width = 30);
    let src = lines("(a) This is\n    next line");
    let col = src[0].len();
    let mut l = src.clone();
    l[0].push(' ');
    let o = reflow_from(
        &l,
        0,
        Some(Cursor {
            line: 0,
            col: col + 1,
        }),
        &r,
    );
    assert_eq!(o.lines, vec!["(a) This is next line"]);
    assert_eq!(
        o.cursor,
        Some(Cursor {
            line: 0,
            col: col + 1
        })
    );
}

#[test]
fn reflow_pulls_up_after_deletion() {
    let r = rules_with(|c| c.width = 20);
    let src = lines("(a) あいうえおかきく\n    けこさしすせそ");
    let mut l = src.clone();
    l[0] = "(a) あいうえおか".to_string(); // deleted 「きく」
    let o = reflow_from(
        &l,
        0,
        Some(Cursor {
            line: 0,
            col: l[0].len(),
        }),
        &r,
    );
    assert_eq!(o.lines, vec!["(a) あいうえおかけこ", "    さしすせそ"]);
    let _ = src;
}

#[test]
fn auto_wrap_pulls_up_only_after_soft_break() {
    let r = rules_with(|c| c.width = 20);
    // deleting from a line that wrapped automatically (was full): pull up
    let before = "(a) あいうえおかきく";
    let now = lines("(a) あいうえおか\n    けこさしすせそ");
    let o = auto_wrap(
        &now,
        Cursor {
            line: 0,
            col: now[0].len(),
        },
        Some(before),
        &r,
    );
    assert_eq!(o.lines, vec!["(a) あいうえおかけこ", "    さしすせそ"]);
    // editing a line that was short already: do not pull up
    let now = lines("(a) あいう\n    けこさしすせそ");
    let o = auto_wrap(
        &now,
        Cursor {
            line: 0,
            col: now[0].len(),
        },
        Some("(a) あいうえ"),
        &r,
    );
    assert_eq!(o.lines, now);
}

#[test]
fn typing_on_new_line_does_not_merge_next_line() {
    // starting to type on a new line does not pull in the line below
    let r = rules();
    let now = lines("(\n第12回 予約システム勉強会 議事録\n<日時> 2026年");
    let o = auto_wrap(&now, Cursor { line: 0, col: 1 }, Some(""), &r);
    assert_eq!(o.lines, now);
}

// ---- column conversion for editors ----

#[test]
fn column_units_round_trip() {
    use jwrap::edit::{ColumnUnit, from_byte_col, to_byte_col};
    let line = "a予𠮷b"; // 1 + 3 + 4 + 1 bytes; 1 + 1 + 2 + 1 in UTF-16
    assert_eq!(to_byte_col(line, 3, ColumnUnit::Char), 8);
    assert_eq!(to_byte_col(line, 4, ColumnUnit::Utf16), 8);
    assert_eq!(to_byte_col(line, 5, ColumnUnit::Byte), 4); // an offset inside a character moves back to its start
    assert_eq!(to_byte_col(line, 99, ColumnUnit::Char), line.len());
    assert_eq!(from_byte_col(line, 8, ColumnUnit::Char), 3);
    assert_eq!(from_byte_col(line, 8, ColumnUnit::Utf16), 4);
    assert_eq!(from_byte_col(line, 8, ColumnUnit::Byte), 8);
}

#[test]
fn format_text_keeps_trailing_newline() {
    let r = rules_with(|c| c.width = 20);
    let src = "(1) 受付開始の直後に予約画面の表示が遅くなる。\r\n";
    assert_eq!(
        format_text(src, &r),
        "(1) 受付開始の直後に\n    予約画面の表示が\n    遅くなる。\n"
    );
    assert_eq!(format_text("", &r), "");
}
