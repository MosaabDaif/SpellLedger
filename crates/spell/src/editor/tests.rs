//! Every answer-box key, one or more tests each.

use super::*;
use crate::key::{Token, parse_keys};

fn any_char(_: char) -> bool {
    true
}

/// An editor in NORMAL with `text`, the cursor on column `col`.
fn normal(text: &str, col: usize) -> Editor {
    let mut ed = Editor::single_line(any_char);
    ed.buf = Buffer::from_text(text);
    ed.mode = EditMode::Normal;
    ed.cursor = Pos::new(0, col);
    // Start with nothing to undo: the text is given, not typed.
    ed.undo.clear();
    ed.recording = None;
    ed
}

/// Feeds keys written in vim notation (`dw`, `<C-r>`, `cwnew<Esc>`).
fn feed(ed: &mut Editor, keys: &str) -> Outcome {
    let mut last = Outcome::Done;
    for token in parse_keys(keys).unwrap() {
        let Token::Key(key) = token else {
            panic!("no <leader> in editor tests")
        };
        last = ed.handle(key);
    }
    last
}

/// Text and cursor column after `keys`, starting from `text` at `col` in NORMAL.
fn after(text: &str, col: usize, keys: &str) -> (String, usize) {
    let mut ed = normal(text, col);
    feed(&mut ed, keys);
    (ed.text(), ed.cursor().col)
}

/// The cursor column after a motion, which must leave the text alone.
fn moved(text: &str, col: usize, keys: &str) -> usize {
    let (t, c) = after(text, col, keys);
    assert_eq!(t, text, "{keys} must not change the text");
    c
}

fn pair(text: &str, col: usize) -> (String, usize) {
    (text.to_string(), col)
}

// Motions.

#[test]
fn h_and_l_stay_on_the_line() {
    assert_eq!(moved("outline", 3, "h"), 2);
    assert_eq!(moved("outline", 0, "h"), 0);
    assert_eq!(moved("outline", 3, "l"), 4);
    assert_eq!(moved("outline", 6, "l"), 6, "l can't pass the last letter");
    assert_eq!(moved("outline", 1, "3l"), 4);
    assert_eq!(moved("outline", 5, "9h"), 0);
}

#[test]
fn word_motions() {
    let text = "the out line";
    assert_eq!(moved(text, 0, "w"), 4);
    assert_eq!(moved(text, 0, "2w"), 8);
    assert_eq!(moved(text, 0, "e"), 2);
    assert_eq!(moved(text, 0, "2e"), 6);
    assert_eq!(moved(text, 9, "b"), 8);
    assert_eq!(moved(text, 11, "2b"), 4);
    assert_eq!(
        moved(text, 8, "w"),
        11,
        "last word: w stops on the last letter"
    );
}

#[test]
fn line_motions() {
    assert_eq!(moved("  a lot", 5, "0"), 0);
    assert_eq!(moved("  a lot", 5, "^"), 2);
    assert_eq!(moved("  a lot", 0, "$"), 6);
}

#[test]
fn find_motions_and_repeats() {
    let text = "seperate";
    assert_eq!(moved(text, 0, "fe"), 1);
    assert_eq!(moved(text, 0, "2fe"), 3);
    assert_eq!(moved(text, 0, "tr"), 3);
    assert_eq!(moved(text, 7, "Fp"), 2);
    assert_eq!(moved(text, 7, "Tp"), 3);
    assert_eq!(moved(text, 0, "fe;"), 3, "; repeats forwards");
    assert_eq!(moved(text, 0, "fe;;,"), 3, ", goes back");
    assert_eq!(moved(text, 0, "fz"), 0, "no z: stay put");
}

// Deleting, replacing and changing.

#[test]
fn x_and_capital_x() {
    assert_eq!(after("outtline", 3, "x"), pair("outline", 3));
    assert_eq!(after("outline", 0, "3x"), pair("line", 0));
    assert_eq!(
        after("outline", 6, "x"),
        pair("outlin", 5),
        "last letter: step back"
    );
    assert_eq!(after("outtline", 4, "X"), pair("outline", 3));
    assert_eq!(after("", 0, "x"), pair("", 0));
}

#[test]
fn r_replaces_letters() {
    assert_eq!(after("seperate", 3, "ra"), pair("separate", 3));
    assert_eq!(after("aaa", 0, "3rb"), pair("bbb", 2));
    assert_eq!(
        after("ab", 0, "3rb"),
        pair("ab", 0),
        "not enough letters: nothing"
    );
}

#[test]
fn r_respects_the_answer_filter() {
    let mut ed = normal("abc", 0);
    ed.accept = |c| c.is_alphabetic();
    feed(&mut ed, "r1");
    assert_eq!(ed.text(), "abc");
}

#[test]
fn s_and_capital_s() {
    assert_eq!(after("wxrd", 1, "sei<Esc>"), pair("weird", 2));
    assert_eq!(after("wierd", 1, "2sei<Esc>"), pair("weird", 2));
    assert_eq!(after("wierd", 3, "Sweird<Esc>"), pair("weird", 4));
}

#[test]
fn tilde_switches_case() {
    assert_eq!(after("wednesday", 0, "~"), pair("Wednesday", 1));
    assert_eq!(after("abc", 0, "2~"), pair("ABc", 2));
    assert_eq!(
        after("ß", 0, "~"),
        pair("ß", 0),
        "no one-letter upper case: unchanged"
    );
}

#[test]
fn delete_with_motions() {
    assert_eq!(after("out line", 0, "dw"), pair("line", 0));
    assert_eq!(after("out line", 0, "de"), pair(" line", 0));
    assert_eq!(after("out line", 3, "d$"), pair("out", 2));
    assert_eq!(after("out line", 3, "D"), pair("out", 2));
    assert_eq!(after("seperate", 0, "dfp"), pair("erate", 0));
    assert_eq!(after("seperate", 0, "dtp"), pair("perate", 0));
    assert_eq!(after("a b c d", 0, "d2w"), pair("c d", 0));
    assert_eq!(after("a b c d", 0, "2dw"), pair("c d", 0));
    assert_eq!(after("out line", 5, "d0"), pair("ine", 0));
    assert_eq!(after("out line", 6, "db"), pair("out ne", 4));
    assert_eq!(after("out line", 6, "dd"), pair("", 0));
    assert_eq!(after("out line", 6, "dl"), pair("out lie", 6));
    assert_eq!(
        after("out line", 7, "dl"),
        pair("out lin", 6),
        "dl on the last letter"
    );
}

#[test]
fn text_objects() {
    assert_eq!(after("a lot more", 3, "diw"), pair("a  more", 2));
    assert_eq!(after("a lot more", 3, "daw"), pair("a more", 2));
    assert_eq!(after("a lot more", 8, "daw"), pair("a lot", 4));
    assert_eq!(
        after("the wierd one", 6, "ciwweird<Esc>"),
        pair("the weird one", 8)
    );
}

#[test]
fn change_with_motions() {
    // cw on a word changes to its end, like ce (vim's special case).
    assert_eq!(after("wierd one", 0, "cwweird<Esc>"), pair("weird one", 4));
    assert_eq!(
        after("ab cd", 1, "cwx<Esc>"),
        pair("ax cd", 1),
        "last letter: only it"
    );
    assert_eq!(after("a b c", 0, "c2wx<Esc>"), pair("x c", 0));
    assert_eq!(after("recieve", 3, "Ceive<Esc>"), pair("receive", 6));
    assert_eq!(after("recieve", 3, "c$eive<Esc>"), pair("receive", 6));
    assert_eq!(after("out line", 0, "ccoutline<Esc>"), pair("outline", 6));
}

// Typing.

#[test]
fn insert_and_append_variants() {
    assert_eq!(after("otline", 1, "iu<Esc>"), pair("outline", 1));
    assert_eq!(after("otline", 0, "au<Esc>"), pair("outline", 1));
    assert_eq!(after("  utline", 5, "Io<Esc>"), pair("  outline", 2));
    assert_eq!(after("outlin", 0, "Ae<Esc>"), pair("outline", 6));
    assert_eq!(after("", 0, "aword<Esc>"), pair("word", 3));
}

#[test]
fn replace_mode_types_over_and_backspace_restores() {
    assert_eq!(after("cat", 0, "Rbook<Esc>"), pair("book", 3));
    assert_eq!(after("cat", 0, "Rbo<BS><BS><Esc>"), pair("cat", 0));
    assert_eq!(
        after("cat", 1, "Rxyz<BS><BS><Esc>"),
        pair("cxt", 1),
        "the appended one goes"
    );
}

#[test]
fn replace_mode_and_r_show_the_underline() {
    let mut ed = normal("abc", 0);
    feed(&mut ed, "R");
    assert_eq!(ed.mode(), EditMode::Replace);
    let mut ed = normal("abc", 0);
    feed(&mut ed, "r");
    assert!(ed.awaiting_replacement());
}

#[test]
fn insert_mode_keys() {
    let mut ed = Editor::single_line(any_char);
    feed(&mut ed, "out line");
    feed(&mut ed, "<C-w>");
    assert_eq!(ed.text(), "out ");
    feed(&mut ed, "<BS><C-h>");
    assert_eq!(ed.text(), "ou");
    feed(&mut ed, "t<Left><Left><Del>");
    assert_eq!(ed.text(), "ot");
    feed(&mut ed, "<End>line<Home><C-u>");
    assert_eq!(ed.text(), "otline", "Ctrl-u deletes before the cursor only");
    feed(&mut ed, "<Right>u");
    assert_eq!(ed.text(), "outline");
}

#[test]
fn ctrl_w_deletes_one_word_or_one_run_of_punctuation() {
    let mut ed = Editor::single_line(any_char);
    feed(&mut ed, "it's  ");
    feed(&mut ed, "<C-w>");
    assert_eq!(ed.text(), "it'", "the blanks and the word s");
    feed(&mut ed, "<C-w>");
    assert_eq!(ed.text(), "it");
}

#[test]
fn the_answer_filter_drops_other_characters() {
    let mut ed = Editor::single_line(|c| c.is_alphabetic());
    feed(&mut ed, "a1b!c");
    assert_eq!(ed.text(), "abc");
}

#[test]
fn esc_steps_the_cursor_back() {
    let mut ed = Editor::single_line(any_char);
    feed(&mut ed, "abc<Esc>");
    assert_eq!((ed.mode(), ed.cursor().col), (EditMode::Normal, 2));
}

// Undo, redo and repeat.

#[test]
fn undo_and_redo() {
    let mut ed = normal("outline", 0);
    feed(&mut ed, "x");
    feed(&mut ed, "x");
    assert_eq!(ed.text(), "tline");
    feed(&mut ed, "u");
    assert_eq!(ed.text(), "utline");
    feed(&mut ed, "u");
    assert_eq!(ed.text(), "outline");
    feed(&mut ed, "u");
    assert_eq!(ed.text(), "outline", "nothing more to undo");
    feed(&mut ed, "<C-r>");
    assert_eq!(ed.text(), "utline");
    feed(&mut ed, "2<C-r>");
    assert_eq!(ed.text(), "tline");
}

#[test]
fn one_insert_is_one_undo_step() {
    let mut ed = Editor::single_line(any_char);
    feed(&mut ed, "out line<Esc>");
    feed(&mut ed, "u");
    assert_eq!(ed.text(), "");
}

#[test]
fn a_change_that_changes_nothing_leaves_no_undo_step() {
    let mut ed = normal("abc", 0);
    feed(&mut ed, "x");
    feed(&mut ed, "i<Esc>");
    feed(&mut ed, "u");
    assert_eq!(ed.text(), "abc", "u undid the x, not the empty insert");
}

#[test]
fn dot_repeats_the_last_change() {
    assert_eq!(after("abcdef", 0, "x.."), pair("def", 0));
    assert_eq!(after("abcdef", 0, "2x."), pair("ef", 0));
    assert_eq!(
        after("abcdefgh", 0, "2x3."),
        pair("fgh", 0),
        "a new count replaces it"
    );
    assert_eq!(after("a b c", 0, "cwx<Esc>w."), pair("x x c", 2));
    assert_eq!(after("ab", 0, "ix<Esc>."), pair("xxab", 0));
    assert_eq!(
        after("abc", 0, "l."),
        pair("abc", 1),
        "motions aren't changes"
    );
}

// Counts and the pending command.

#[test]
fn counts_and_pending_keys() {
    let mut ed = normal("a b c d", 0);
    assert_eq!(feed(&mut ed, "2d"), Outcome::Pending);
    let shown: String = ed.pending_keys().iter().map(|k| k.display()).collect();
    assert_eq!(shown, "2d");
    assert_eq!(feed(&mut ed, "w"), Outcome::Done);
    assert!(ed.pending_keys().is_empty());
    assert_eq!(ed.text(), "c d");
}

#[test]
fn esc_cancels_a_pending_command() {
    let mut ed = normal("abc", 0);
    feed(&mut ed, "d<Esc>x");
    assert_eq!(ed.text(), "bc");
}

#[test]
fn unknown_keys_are_unhandled_and_drop_the_command() {
    let mut ed = normal("abc", 0);
    assert_eq!(feed(&mut ed, "dz"), Outcome::Unhandled);
    assert!(ed.pending_keys().is_empty());
    assert_eq!(feed(&mut ed, "Q"), Outcome::Unhandled);
}

/// The `:help` tables may only list keys that work: every key in them must be
/// accepted (done, or waiting for more) by the editor.
#[test]
fn help_tables_only_list_working_keys() {
    let notation = |word: &str| -> String {
        match word {
            "Ctrl-r" => "<C-r>".into(),
            "Ctrl-h" => "<C-h>".into(),
            "Ctrl-w" => "<C-w>".into(),
            "Ctrl-u" => "<C-u>".into(),
            "Backspace" => "<BS>".into(),
            "Del" => "<Del>".into(),
            "←" => "<Left>".into(),
            "→" => "<Right>".into(),
            "Home" => "<Home>".into(),
            "End" => "<End>".into(),
            // `;` and `,` repeat a find, so there must be one first.
            ";" => "fo;".into(),
            "," => "fo;,".into(),
            other => other.replace("{motion}", "w"),
        }
    };
    for (keys, _) in NORMAL_KEYS {
        for word in keys.split_whitespace() {
            let mut ed = normal("hello world", 3);
            let outcome = feed(&mut ed, &notation(word));
            assert_ne!(outcome, Outcome::Unhandled, "NORMAL {word}");
        }
    }
    for (keys, _) in INSERT_KEYS {
        for word in keys.split_whitespace() {
            let mut ed = Editor::single_line(any_char);
            feed(&mut ed, "hello");
            assert_ne!(
                feed(&mut ed, &notation(word)),
                Outcome::Unhandled,
                "INSERT {word}"
            );
        }
    }
}

// Regressions from the M1 review: each is the reviewer's scenario, checked against vim.

#[test]
fn till_with_the_target_next_to_the_cursor() {
    assert_eq!(after("well-known", 3, "dt-"), pair("wel-known", 3));
    assert_eq!(after("well-known", 3, "ct-X<Esc>"), pair("welX-known", 3));
    // `;` after `t` steps past the match right next to the cursor.
    assert_eq!(moved("abc-def-ghi", 0, "t-;"), 6);
    assert_eq!(moved("abc-def-ghi", 10, "T-;"), 4);
}

#[test]
fn counts_past_the_last_word_reach_the_edge() {
    assert_eq!(after("ab", 1, "ceX<Esc>"), pair("aX", 1));
    assert_eq!(after("ab", 1, "de"), pair("a", 0));
    assert_eq!(after("ab cd", 0, "3cwX<Esc>"), pair("X", 0));
    assert_eq!(moved("ab cd ef", 6, "5b"), 0);
}

#[test]
fn huge_counts_are_capped_not_a_crash() {
    assert_eq!(after("abc", 1, "99999999999999999999x"), pair("a", 0));
    assert_eq!(
        after("abc", 1, "99999999999999999999ra"),
        pair("abc", 1),
        "not enough letters"
    );
    assert_eq!(after("abc", 1, "99999999999999999999~"), pair("aBC", 2));
    assert_eq!(after("abc", 1, "99999999999d99999999999w"), pair("a", 0));
}

#[test]
fn dot_replaces_the_whole_count() {
    assert_eq!(after("a b c d e f g h", 0, "d3w2."), pair("f g h", 0));
    assert_eq!(after("ab", 0, "ix<Esc>3."), pair("xxxxab", 2));
    assert_eq!(after("ab", 0, "3ix<Esc>"), pair("xxxab", 2));
}

#[test]
fn around_word_on_blanks_takes_the_next_word() {
    assert_eq!(after("ab   cd", 3, "daw"), pair("ab", 1));
}

#[test]
fn word_motions_by_words_with_capitals() {
    // i t ' s _ a - l o t _ o f
    // 0 1 2 3 4 5 6 7 8 9 10 11 12
    let text = "it's a-lot of";
    assert_eq!(moved(text, 0, "w"), 2, "w stops at the apostrophe");
    assert_eq!(moved(text, 0, "W"), 5, "W doesn't");
    assert_eq!(moved(text, 0, "2W"), 11);
    assert_eq!(moved(text, 0, "E"), 3);
    assert_eq!(moved(text, 5, "E"), 9);
    assert_eq!(moved(text, 11, "B"), 5);
    assert_eq!(moved(text, 9, "B"), 5);
    assert_eq!(moved(text, 9, "b"), 7, "b stops after the hyphen");
}

#[test]
fn operators_with_word_motions() {
    let text = "it's a-lot of";
    assert_eq!(after(text, 0, "dW"), pair("a-lot of", 0));
    assert_eq!(after(text, 0, "cWthat<Esc>"), pair("that a-lot of", 3));
    assert_eq!(after(text, 5, "dE"), pair("it's  of", 5));
    assert_eq!(after(text, 9, "dB"), pair("it's t of", 5));
}

// The writing editor: many lines, yank and put, VISUAL.

/// The writing editor holding `text`, the cursor at (`line`, `col`) in NORMAL.
fn writing(text: &str, line: usize, col: usize) -> Editor {
    let mut ed = Editor::multi_line(text);
    ed.cursor = Pos::new(line, col);
    ed
}

/// Text and cursor after `keys` in the writing editor.
fn after_lines(text: &str, at: (usize, usize), keys: &str) -> (String, (usize, usize)) {
    let mut ed = writing(text, at.0, at.1);
    feed(&mut ed, keys);
    (ed.text(), (ed.cursor().line, ed.cursor().col))
}

#[test]
fn j_and_k_keep_their_column_across_short_lines() {
    let mut ed = writing("a long line\nab\nanother line", 0, 6);
    feed(&mut ed, "j");
    assert_eq!(ed.cursor(), Pos::new(1, 1), "as far as the short line goes");
    feed(&mut ed, "j");
    assert_eq!(
        ed.cursor(),
        Pos::new(2, 6),
        "back to the column it aimed for"
    );
    feed(&mut ed, "2k");
    assert_eq!(ed.cursor(), Pos::new(0, 6));
    feed(&mut ed, "$j");
    assert_eq!(
        ed.cursor(),
        Pos::new(1, 1),
        "$ then j: the end of each line"
    );
}

#[test]
fn gg_and_g_go_to_lines() {
    let text = "one\n  two\nthree";
    assert_eq!(after_lines(text, (0, 0), "G").1, (2, 0));
    assert_eq!(after_lines(text, (2, 3), "gg").1, (0, 0));
    assert_eq!(
        after_lines(text, (0, 0), "2G").1,
        (1, 2),
        "the first letter"
    );
    assert_eq!(after_lines(text, (0, 0), "2gg").1, (1, 2));
}

#[test]
fn whole_line_operators() {
    let text = "one\ntwo\nthree\nfour";
    assert_eq!(after_lines(text, (1, 1), "dd").0, "one\nthree\nfour");
    assert_eq!(after_lines(text, (1, 1), "2dd").0, "one\nfour");
    assert_eq!(after_lines(text, (1, 1), "dj").0, "one\nfour");
    assert_eq!(after_lines(text, (2, 1), "dk").0, "one\nfour");
    assert_eq!(after_lines(text, (1, 0), "dG").0, "one");
    assert_eq!(after_lines(text, (2, 0), "dgg").0, "four");
    assert_eq!(
        after_lines(text, (1, 1), "ccnew<Esc>"),
        ("one\nnew\nthree\nfour".into(), (1, 2))
    );
    assert_eq!(
        after_lines("only", (0, 2), "dd").0,
        "",
        "the last line empties"
    );
}

#[test]
fn yank_and_put_lines_and_letters() {
    let text = "one\ntwo";
    assert_eq!(
        after_lines(text, (0, 0), "yyp"),
        ("one\none\ntwo".into(), (1, 0))
    );
    assert_eq!(
        after_lines(text, (1, 0), "yyP"),
        ("one\ntwo\ntwo".into(), (1, 0))
    );
    assert_eq!(after_lines(text, (0, 0), "Yjp").0, "one\ntwo\none");
    assert_eq!(
        after_lines(text, (0, 0), "yj2p").0,
        "one\none\ntwo\none\ntwo\ntwo"
    );
    assert_eq!(
        after_lines("cat dog", (0, 0), "yiw$p"),
        ("cat dogcat".into(), (0, 9))
    );
    assert_eq!(after_lines("cat dog", (0, 4), "yeP").0, "cat dogdog");
    // A delete fills the register too: xp swaps two letters, ddp two lines.
    assert_eq!(after_lines("teh", (0, 1), "xp").0, "the");
    assert_eq!(after_lines("two\none", (0, 0), "ddp").0, "one\ntwo");
}

#[test]
fn put_in_an_answer_box_stays_on_its_line() {
    assert_eq!(after("ab", 0, "yyp"), pair("aabb", 2));
    // Nothing yanked: p does nothing.
    assert_eq!(after("ab", 0, "p"), pair("ab", 0));
}

#[test]
fn open_lines_and_join() {
    let text = "one\nthree";
    assert_eq!(
        after_lines(text, (0, 1), "otwo<Esc>"),
        ("one\ntwo\nthree".into(), (1, 2))
    );
    assert_eq!(after_lines(text, (1, 1), "Otwo<Esc>").0, "one\ntwo\nthree");
    assert_eq!(
        after_lines(text, (0, 1), "otwo<Esc>j.").0,
        "one\ntwo\nthree\ntwo"
    );
    assert_eq!(
        after_lines("one\n   two", (0, 0), "J"),
        ("one two".into(), (0, 3))
    );
    assert_eq!(after_lines("a\nb\nc", (0, 0), "3J").0, "a b c");
    assert_eq!(
        after_lines("a\n\nb", (0, 0), "J").0,
        "a\nb",
        "an empty line adds no space"
    );
}

#[test]
fn enter_and_backspace_make_and_join_lines() {
    let mut ed = writing("ab", 0, 0);
    feed(&mut ed, "a<CR>x");
    assert_eq!(ed.text(), "a\nxb");
    feed(&mut ed, "<BS><BS>");
    assert_eq!(ed.text(), "ab", "Backspace at a line's start joins it up");
    feed(&mut ed, "<Esc>u");
    assert_eq!(ed.text(), "ab");
}

#[test]
fn paragraphs_and_half_pages() {
    let text = "one\ntwo\n\nthree";
    assert_eq!(after_lines(text, (0, 0), "}").1, (2, 0));
    assert_eq!(after_lines(text, (0, 0), "d}").0, "\nthree");
    assert_eq!(after_lines(text, (3, 2), "{").1, (2, 0));
    let mut ed = writing(&vec!["x"; 30].join("\n"), 0, 0);
    ed.set_page(10);
    feed(&mut ed, "<C-d>");
    assert_eq!(ed.cursor().line, 5);
    feed(&mut ed, "<C-u>");
    assert_eq!(ed.cursor().line, 0);
}

#[test]
fn visual_selects_with_motions_and_acts_on_it() {
    let text = "the quick brown fox";
    assert_eq!(
        after_lines(text, (0, 4), "ved"),
        ("the  brown fox".into(), (0, 4))
    );
    assert_eq!(after_lines(text, (0, 4), "vex").0, "the  brown fox");
    assert_eq!(
        after_lines(text, (0, 4), "viwcslow<Esc>").0,
        "the slow brown fox"
    );
    assert_eq!(
        after_lines(text, (0, 4), "vey$p").0,
        "the quick brown foxquick"
    );
    assert_eq!(after_lines(text, (0, 4), "ve~").0, "the QUICK brown fox");
    assert_eq!(
        after_lines(text, (0, 8), "vbod").0,
        "the  brown fox",
        "o: the other end"
    );
    let lines = "one\ntwo\nthree";
    assert_eq!(after_lines(lines, (0, 1), "Vjd").0, "three");
    assert_eq!(after_lines(lines, (0, 1), "vjd").0, "oo\nthree");
    assert_eq!(after_lines(lines, (1, 0), "Vyp").0, "one\ntwo\ntwo\nthree");
}

#[test]
fn visual_leaves_with_esc_and_switches_kinds() {
    let mut ed = writing("one two", 0, 0);
    feed(&mut ed, "v");
    assert_eq!(ed.mode(), EditMode::Visual);
    feed(&mut ed, "V");
    assert_eq!(ed.mode(), EditMode::VisualLine);
    assert_eq!(ed.selection(), Some((Pos::new(0, 0), Pos::new(0, 0), true)));
    feed(&mut ed, "V");
    assert_eq!(ed.mode(), EditMode::Normal);
    feed(&mut ed, "vw<Esc>");
    assert_eq!(ed.mode(), EditMode::Normal);
    assert_eq!(ed.text(), "one two");
}

#[test]
fn a_visual_change_is_not_repeated_by_dot() {
    let (text, _) = after_lines("aa bb cc", (0, 0), "xvd.");
    // x: "a bb cc"; vd: " bb cc"; `.` repeats x, not the selection's delete.
    assert_eq!(text, "bb cc");
}

#[test]
fn replace_and_paste_are_single_undo_steps() {
    let mut ed = writing("I recieve it", 0, 0);
    ed.replace(Pos::new(0, 2), Pos::new(0, 9), "receive");
    assert_eq!(ed.text(), "I receive it");
    feed(&mut ed, "u");
    assert_eq!(ed.text(), "I recieve it");
    feed(&mut ed, "A ");
    ed.paste("one\r\ntwo");
    feed(&mut ed, "<Esc>");
    assert_eq!(ed.text(), "I recieve it one\ntwo");
    feed(&mut ed, "u");
    assert_eq!(ed.text(), "I recieve it");
}

#[test]
fn every_writing_and_visual_key_in_the_tables_works() {
    let notation = |keys: &str| -> String {
        match keys {
            "Ctrl-d" => "<C-d>".into(),
            "Ctrl-u" => "<C-u>".into(),
            "Enter" => "<CR>".into(),
            "↑" => "<Up>".into(),
            "↓" => "<Down>".into(),
            "Esc" => "<Esc>".into(),
            "…" => "l".into(),
            other => other.to_string(),
        }
    };
    let text = "hello world\nsecond line\n\nthird";
    for (keys, _) in WRITING_KEYS {
        for word in keys.split_whitespace() {
            let mut ed = writing(text, 1, 3);
            ed.set_page(4);
            assert_ne!(feed(&mut ed, &notation(word)), Outcome::Unhandled, "{word}");
        }
    }
    for (keys, _) in WRITING_INSERT_KEYS {
        for word in keys.split_whitespace() {
            let mut ed = writing(text, 1, 3);
            feed(&mut ed, "i");
            assert_ne!(feed(&mut ed, &notation(word)), Outcome::Unhandled, "{word}");
        }
    }
    for (keys, _) in VISUAL_KEYS {
        for word in keys.split_whitespace() {
            let mut ed = writing(text, 1, 3);
            feed(&mut ed, "v");
            assert_ne!(feed(&mut ed, &notation(word)), Outcome::Unhandled, "{word}");
        }
    }
}

// Regressions from the M4 review: each is the reviewer's scenario, checked against vim.

#[test]
fn replace_then_moving_never_writes_on_another_line() {
    let (text, _) = after_lines("abc\ndefg", (0, 0), "RXY<Down><BS><Esc>");
    assert_eq!(text, "XYc\ndefg");
}

#[test]
fn an_operator_ending_at_a_line_start_keeps_the_line_break() {
    let text = "one\ntwo\n\nthree";
    assert_eq!(after_lines(text, (0, 1), "d}").0, "o\n\nthree");
    assert_eq!(
        after_lines(text, (0, 0), "d}").0,
        "\nthree",
        "from the start: whole lines"
    );
    assert_eq!(
        after_lines("a b\nc", (0, 2), "dw").0,
        "a \nc",
        "dw on a line's last word"
    );
    assert_eq!(after_lines("a b\nc d e", (0, 0), "d3w").0, "d e");
    assert_eq!(
        after_lines("a\n\nb", (1, 0), "dw").0,
        "a\nb",
        "dw on an empty line"
    );
}

#[test]
fn the_sticky_column_ends_with_an_edit() {
    let text = "first line\nsecond line\nthird line";
    let (_, at) = after_lines(text, (0, 0), "jA!<Esc>j");
    assert_eq!(at, (2, 9));
}

#[test]
fn a_count_on_o_opens_that_many_lines() {
    assert_eq!(
        after_lines("one\nthree", (0, 0), "3oab<Esc>").0,
        "one\nab\nab\nab\nthree"
    );
}

#[test]
fn a_paste_is_repeated_by_dot() {
    let mut ed = writing("one\ntwo", 0, 0);
    feed(&mut ed, "A");
    ed.paste(" more");
    feed(&mut ed, "<Esc>j.");
    assert_eq!(ed.text(), "one more\ntwo more");
}
