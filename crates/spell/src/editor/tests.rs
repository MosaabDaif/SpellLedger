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
