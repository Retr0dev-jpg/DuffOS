use super::*;

fn document(text: &str) -> Document {
    Document::from_text(text).unwrap()
}

fn at(line: usize, column: usize) -> Position {
    Position::new(line, column)
}

/// Types text one character at a time, the way the keyboard does.
fn type_text(document: &mut Document, text: &str) {
    let mut buffer = [0u8; 4];
    for ch in text.chars() {
        assert!(document.insert(ch.encode_utf8(&mut buffer)));
    }
}

#[test]
fn a_new_document_is_one_empty_line() {
    let document = Document::new();
    assert_eq!(document.line_count(), 1);
    assert_eq!(document.line(0), &[] as &[char]);
    assert_eq!(document.line(7), &[] as &[char]);
    assert_eq!(document.text(), "");
    assert!(document.is_empty());
    assert_eq!(document.caret(), at(0, 0));
    assert_eq!(document.selection(), None);
    assert!(!document.is_modified() && !document.can_undo() && !document.can_redo());
}

#[test]
fn text_is_read_and_written_with_its_line_ends() {
    let unix = document("one\ntwo\n");
    assert_eq!(unix.line_count(), 3);
    assert_eq!(unix.line_ending(), LineEnding::Lf);
    assert_eq!(unix.text(), "one\ntwo\n");
    assert_eq!(unix.len(), 8);

    let dos = document("one\r\ntwo\r\nthree");
    assert_eq!(dos.line_count(), 3);
    assert_eq!(dos.line(1).iter().collect::<String>(), "two");
    assert_eq!(dos.line_ending(), LineEnding::CrLf);
    assert_eq!(dos.text(), "one\r\ntwo\r\nthree");

    // The first line end decides.
    assert_eq!(document("a\nb\r\nc").text(), "a\nb\nc");
    assert_eq!(document("a\r\nb\nc").text(), "a\r\nb\r\nc");
    assert_eq!(document("no line end").text(), "no line end");
    assert_eq!(document("").line_count(), 1);
    // What is typed into a DOS file gets DOS line ends too.
    let mut dos = document("a\r\n");
    dos.move_to_end(false);
    dos.insert("b\nc");
    assert_eq!(dos.text(), "a\r\nb\r\nc");
}

#[test]
fn typing_and_removing() {
    let mut document = Document::new();
    type_text(&mut document, "hello");
    assert_eq!(document.text(), "hello");
    assert_eq!(document.caret(), at(0, 5));
    assert!(document.is_modified());
    document.insert("\n");
    type_text(&mut document, "world");
    assert_eq!(document.text(), "hello\nworld");
    assert_eq!(document.caret(), at(1, 5));

    assert!(document.backspace());
    assert_eq!(document.text(), "hello\nworl");
    document.move_home(false);
    // Backspace at the start of a line joins it to the one before.
    assert!(document.backspace());
    assert_eq!(document.text(), "helloworl");
    assert_eq!(document.caret(), at(0, 5));
    assert!(document.delete());
    assert_eq!(document.text(), "helloorl");
    document.move_to_end(false);
    assert!(!document.delete());
    document.move_to_start(false);
    assert!(!document.backspace());
    assert_eq!(document.text(), "helloorl");

    // Delete at the end of a line joins the next one to it.
    let mut document = super::tests::document("ab\ncd");
    document.move_end(false);
    assert!(document.delete());
    assert_eq!(document.text(), "abcd");
    assert_eq!(document.line_count(), 1);
}

#[test]
fn pasting_several_lines() {
    let mut document = document("start end");
    document.move_to(at(0, 6), false);
    assert!(document.insert("one\r\ntwo\nthree "));
    assert_eq!(document.text(), "start one\ntwo\nthree end");
    assert_eq!(document.caret(), at(2, 6));
    assert_eq!(document.line_count(), 3);
    assert_eq!(document.len(), 23);
    assert!(document.undo());
    assert_eq!(document.text(), "start end");
    assert_eq!(document.caret(), at(0, 6));
    assert!(document.redo());
    assert_eq!(document.text(), "start one\ntwo\nthree end");
    assert_eq!(document.caret(), at(2, 6));
}

#[test]
fn the_caret_moves() {
    let mut document = document("first line\n\nthird");
    document.move_right(false);
    document.move_right(false);
    assert_eq!(document.caret(), at(0, 2));
    document.move_left(false);
    assert_eq!(document.caret(), at(0, 1));
    document.move_end(false);
    assert_eq!(document.caret(), at(0, 10));
    // Over the end of a line to the next one, and back.
    document.move_right(false);
    assert_eq!(document.caret(), at(1, 0));
    document.move_left(false);
    assert_eq!(document.caret(), at(0, 10));
    document.move_home(false);
    assert_eq!(document.caret(), at(0, 0));
    document.move_left(false);
    assert_eq!(document.caret(), at(0, 0));
    document.move_to_end(false);
    assert_eq!(document.caret(), at(2, 5));
    document.move_right(false);
    assert_eq!(document.caret(), at(2, 5));
    document.move_to_start(false);
    assert_eq!(document.caret(), at(0, 0));
    // A place that does not exist becomes the nearest one that does.
    document.move_to(at(1, 9), false);
    assert_eq!(document.caret(), at(1, 0));
    document.move_to(at(99, 99), false);
    assert_eq!(document.caret(), at(2, 5));
}

#[test]
fn up_and_down_keep_the_column() {
    let mut document = document("a long first line\nab\n\nthe fourth line");
    document.move_to(at(0, 12), false);
    document.move_lines(1, false);
    assert_eq!(document.caret(), at(1, 2));
    document.move_lines(1, false);
    assert_eq!(document.caret(), at(2, 0));
    document.move_lines(1, false);
    assert_eq!(document.caret(), at(3, 12));
    // Down in the last line goes to its end, up in the first to its start.
    document.move_lines(1, false);
    assert_eq!(document.caret(), at(3, 15));
    document.move_lines(-3, false);
    assert_eq!(document.caret(), at(0, 12));
    document.move_lines(-1, false);
    assert_eq!(document.caret(), at(0, 0));
    // Moving sideways forgets the column.
    document.move_to(at(0, 12), false);
    document.move_lines(1, false);
    document.move_left(false);
    document.move_lines(-1, false);
    assert_eq!(document.caret(), at(0, 1));
    // Several lines at once, as Page Down does.
    document.move_lines(100, false);
    assert_eq!(document.caret().line, 3);
}

#[test]
fn tabs_take_room() {
    let document = document("\tab\tc");
    assert_eq!(document.cell(0, 0), 0);
    assert_eq!(document.cell(0, 1), 4);
    assert_eq!(document.cell(0, 3), 6);
    assert_eq!(document.cell(0, 4), 8);
    assert_eq!(document.cell(0, 5), 9);
    assert_eq!(document.cell(0, 99), 9);
    assert_eq!(document.widest_line(), 9);
    // A cell in the first half of a tab belongs to the place in front of it.
    assert_eq!(document.column_at_cell(0, 0), 0);
    assert_eq!(document.column_at_cell(0, 1), 0);
    assert_eq!(document.column_at_cell(0, 2), 1);
    assert_eq!(document.column_at_cell(0, 4), 1);
    assert_eq!(document.column_at_cell(0, 5), 2);
    assert_eq!(document.column_at_cell(0, 7), 4);
    assert_eq!(document.column_at_cell(0, 8), 4);
    assert_eq!(document.column_at_cell(0, 9), 5);
    assert_eq!(document.column_at_cell(0, 50), 5);
    assert_eq!(document.column_at_cell(3, 2), 0);
}

#[test]
fn selecting() {
    let mut document = document("one two\nthree");
    document.move_right(true);
    document.move_right(true);
    assert_eq!(document.selection(), Some((at(0, 0), at(0, 2))));
    assert_eq!(document.selected_text().as_deref(), Some("on"));
    // Backwards past where it began.
    document.move_to(at(0, 4), false);
    document.move_left(true);
    document.move_left(true);
    assert_eq!(document.selection(), Some((at(0, 2), at(0, 4))));
    assert_eq!(document.caret(), at(0, 2));
    // Without Shift the caret goes to the end of the selection it leaves.
    document.move_right(false);
    assert_eq!((document.caret(), document.selection()), (at(0, 4), None));
    document.move_left(true);
    document.move_left(false);
    assert_eq!(document.caret(), at(0, 3));
    // Across lines.
    document.move_to(at(0, 4), false);
    document.move_lines(1, true);
    assert_eq!(document.selected_text().as_deref(), Some("two\nthre"));
    document.select_all();
    assert_eq!(document.selected_text().as_deref(), Some("one two\nthree"));
    assert_eq!(document.caret(), at(1, 5));
    // Coming back to where it began selects nothing.
    document.move_to(at(0, 1), false);
    document.move_right(true);
    document.move_left(true);
    assert_eq!(document.selection(), None);
    assert_eq!(document.selected_text(), None);
    document.select_all();
    document.clear_selection();
    assert_eq!(document.selection(), None);
}

#[test]
fn typing_replaces_the_selection() {
    let mut document = document("one two three");
    document.move_to(at(0, 4), false);
    document.move_to(at(0, 7), true);
    document.insert("2");
    assert_eq!(document.text(), "one 2 three");
    assert_eq!(document.caret(), at(0, 5));
    document.select_all();
    assert!(document.backspace());
    assert_eq!(document.text(), "");
    assert!(document.undo());
    assert_eq!(document.text(), "one 2 three");
    // The selection is back as it was.
    assert_eq!(document.selected_text().as_deref(), Some("one 2 three"));
    document.move_to(at(0, 0), false);
    document.move_to(at(0, 4), true);
    assert_eq!(document.cut().as_deref(), Some("one "));
    assert_eq!(document.text(), "2 three");
    assert_eq!(document.cut(), None);
    document.select_all();
    assert!(document.delete());
    assert_eq!(document.text(), "");
}

#[test]
fn words() {
    let mut document = document("let x_1 = foo(bar);\n  next");
    document.move_word_right(false);
    assert_eq!(document.caret(), at(0, 3));
    document.move_word_right(false);
    assert_eq!(document.caret(), at(0, 7));
    document.move_word_right(false);
    assert_eq!(document.caret(), at(0, 13));
    document.move_word_right(false);
    assert_eq!(document.caret(), at(0, 17));
    // Over the end of the line to the next word.
    document.move_word_right(false);
    assert_eq!(document.caret(), at(1, 6));
    document.move_word_right(false);
    assert_eq!(document.caret(), at(1, 6));
    document.move_word_left(false);
    assert_eq!(document.caret(), at(1, 2));
    document.move_word_left(false);
    assert_eq!(document.caret(), at(0, 14));
    document.move_word_left(true);
    assert_eq!(document.selected_text().as_deref(), Some("foo("));
    document.move_to_start(false);
    document.move_word_left(false);
    assert_eq!(document.caret(), at(0, 0));

    document.select_word(at(0, 5));
    assert_eq!(document.selected_text().as_deref(), Some("x_1"));
    document.select_word(at(0, 4));
    assert_eq!(document.selected_text().as_deref(), Some("x_1"));
    // Not on a word: the one character there.
    document.select_word(at(0, 8));
    assert_eq!(document.selected_text().as_deref(), Some("="));
    document.select_word(at(0, 19));
    assert_eq!(document.selection(), None);
    document.select_line(0);
    assert_eq!(document.selected_text().as_deref(), Some("let x_1 = foo(bar);\n"));
    document.select_line(1);
    assert_eq!(document.selected_text().as_deref(), Some("  next"));
    document.select_line(9);
    assert_eq!(document.selected_text().as_deref(), Some("  next"));
}

#[test]
fn undo_and_redo() {
    let mut document = Document::new();
    type_text(&mut document, "one two");
    document.insert("\n");
    type_text(&mut document, "three");
    assert_eq!(document.text(), "one two\nthree");
    // Typed words are taken back one at a time, each with its blank.
    assert!(document.undo());
    assert_eq!(document.text(), "one two\n");
    assert!(document.undo());
    assert_eq!(document.text(), "one two");
    assert!(document.undo());
    assert_eq!(document.text(), "one ");
    assert!(document.undo());
    assert_eq!(document.text(), "");
    assert!(!document.undo());
    assert!(!document.is_modified());
    assert!(document.redo());
    assert!(document.redo());
    assert_eq!(document.text(), "one two");
    assert_eq!(document.caret(), at(0, 7));
    // Something new forgets what was taken back.
    type_text(&mut document, "!");
    assert!(!document.redo());
    assert_eq!(document.text(), "one two!");

    // Moving the caret ends a step.
    let mut document = Document::new();
    type_text(&mut document, "ab");
    document.move_left(false);
    document.move_right(false);
    type_text(&mut document, "cd");
    assert!(document.undo());
    assert_eq!(document.text(), "ab");
    // Removing is taken back with the caret where it was.
    document.move_home(false);
    document.delete();
    document.delete();
    assert_eq!(document.text(), "");
    assert!(document.undo());
    assert_eq!((document.text().as_str(), document.caret()), ("b", at(0, 0)));
    assert!(document.undo());
    assert_eq!(document.text(), "ab");
}

#[test]
fn modified_follows_saving_and_undo() {
    let mut document = document("text");
    assert!(!document.is_modified());
    document.move_to_end(false);
    type_text(&mut document, "s");
    assert!(document.is_modified());
    document.mark_saved();
    assert!(!document.is_modified());
    type_text(&mut document, "!");
    assert!(document.is_modified());
    // Back to what was saved: not modified. Further back: modified again.
    assert!(document.undo());
    assert_eq!(document.text(), "texts");
    assert!(!document.is_modified());
    assert!(document.undo());
    assert_eq!(document.text(), "text");
    assert!(document.is_modified());
    assert!(document.redo());
    assert!(!document.is_modified());
    // Moving around changes nothing.
    document.select_all();
    document.move_left(false);
    assert!(!document.is_modified());
}

#[test]
fn old_steps_are_forgotten() {
    let mut document = Document::new();
    for _ in 0..MAX_UNDO + 10 {
        assert!(document.insert("\n"));
    }
    let mut steps = 0;
    while document.undo() {
        steps += 1;
    }
    assert_eq!(steps, MAX_UNDO);
    assert_eq!(document.line_count(), 11);
}

#[test]
fn a_single_line_stays_one() {
    let mut field = Document::single_line();
    assert!(field.insert("one\ntwo\r\nthree"));
    assert_eq!(field.text(), "one two three");
    assert_eq!(field.line_count(), 1);
    field.insert("\n");
    assert_eq!(field.text(), "one two three ");
    field.move_lines(-1, false);
    assert_eq!(field.caret(), at(0, 0));
    field.move_lines(1, true);
    assert_eq!(field.selected_text().as_deref(), Some("one two three "));
}

#[test]
fn a_document_has_a_longest_size() {
    let big = "x".repeat(MAX_CHARS);
    let mut document = document(&big);
    assert_eq!(document.len(), MAX_CHARS);
    assert!(!document.insert("y"));
    assert_eq!(document.len(), MAX_CHARS);
    assert!(!document.is_modified());
    // Typing over a selection is fine if the result is not longer.
    document.move_right(true);
    assert!(document.insert("y"));
    assert!(!document.insert("zz"));
    assert!(Document::from_text(&"x".repeat(MAX_CHARS + 1)).is_none());
}

#[test]
fn finding() {
    let mut document = document("The cat sat.\nA Cat is a CAT.\nNo dog here.");
    assert!(document.find("cat", true));
    assert_eq!(document.selection(), Some((at(0, 4), at(0, 7))));
    assert!(document.find("cat", true));
    assert_eq!(document.selection(), Some((at(1, 2), at(1, 5))));
    assert!(document.find("cat", true));
    assert_eq!(document.selection(), Some((at(1, 11), at(1, 14))));
    // Around the end to the first one again.
    assert!(document.find("cat", true));
    assert_eq!(document.selection(), Some((at(0, 4), at(0, 7))));
    // And backwards around the start.
    assert!(document.find("cat", false));
    assert_eq!(document.selection(), Some((at(1, 11), at(1, 14))));
    assert!(document.find("cat", false));
    assert_eq!(document.selection(), Some((at(1, 2), at(1, 5))));
    assert!(document.find("cat", false));
    assert_eq!(document.selection(), Some((at(0, 4), at(0, 7))));

    // What is not there leaves the caret alone.
    assert!(!document.find("bird", true));
    assert!(!document.find("bird", false));
    assert!(!document.find("", true));
    assert_eq!(document.selection(), Some((at(0, 4), at(0, 7))));
    // The only one is found again and again.
    assert!(document.find("dog", true));
    assert!(document.find("dog", true));
    assert_eq!(document.selection(), Some((at(2, 3), at(2, 6))));
    assert!(document.find("dog", false));
    assert_eq!(document.selection(), Some((at(2, 3), at(2, 6))));
    // Overlapping places, and a needle longer than a line.
    let mut document = super::tests::document("aaaa");
    assert!(document.find("aa", true));
    assert_eq!(document.selection(), Some((at(0, 0), at(0, 2))));
    assert!(document.find("aa", true));
    assert_eq!(document.selection(), Some((at(0, 2), at(0, 4))));
    assert!(!document.find("aaaaa", true));
}

#[test]
fn a_letter_and_its_accent_are_one_sign() {
    // "perché è così" as a Mac writes it, and as a keyboard does.
    let (mac, plain) = ("perche\u{301} e\u{300} cosi\u{300}", "perché è così");
    let mut document = document(mac);
    assert_eq!((document.text().as_str(), document.len()), (mac, 16));
    assert_eq!(document.widest_line(), 13);
    // One step for each sign, there and back, and each of them one cell further on.
    let mut places = Vec::new();
    for cell in 0..=13 {
        assert_eq!(document.cell(0, document.caret().column), cell);
        assert_eq!((document.column_at_cell(0, cell), cell), (document.caret().column, document.signs_before(document.caret())));
        places.push(document.caret());
        document.move_right(false);
    }
    assert_eq!(document.caret(), at(0, 16));
    for &place in places.iter().rev() {
        assert_eq!(document.caret(), place);
        document.move_left(false);
    }
    // Nobody can put the caret between the two.
    document.move_to(at(0, 6), false);
    assert_eq!(document.caret(), at(0, 5));
    // Words are what they are.
    document.move_word_right(false);
    assert_eq!(document.caret(), at(0, 7));
    document.move_word_left(false);
    assert_eq!(document.caret(), at(0, 0));
    document.select_word(at(0, 8));
    assert_eq!(document.selected_text().as_deref(), Some("e\u{300}"));

    // Both ways to write it are found with either, and never half of a sign.
    for text in [mac, plain] {
        for needle in ["COSÌ", "cosi\u{300}"] {
            let mut document = super::tests::document(text);
            for forward in [true, false] {
                assert!(document.find(needle, forward));
                assert_eq!(document.selected_text().unwrap(), text[text.find('c').map_or(0, |_| text.rfind(' ').unwrap() + 1)..]);
            }
            assert!(!document.find("i", true));
            assert!(document.find("e", true));
            assert_eq!(document.selection(), Some((at(0, 1), at(0, 2))));
            assert!(document.find("e", true));
            assert_eq!(document.selection(), Some((at(0, 1), at(0, 2))));
        }
    }

    // Both go with one key, and come back with one step.
    document.move_to_end(false);
    assert!(document.backspace());
    assert_eq!(document.text(), "perche\u{301} e\u{300} cos");
    assert!(document.undo());
    document.move_to(at(0, 5), false);
    assert!(document.delete());
    assert_eq!(document.text(), "perch e\u{300} cosi\u{300}");
    assert!(document.undo());
    assert_eq!(document.text(), mac);
}

#[test]
fn a_letter_that_comes_in_front_of_an_accent_takes_it() {
    let mut document = document("\u{301}!");
    assert_eq!(document.widest_line(), 2);
    assert!(document.insert("e"));
    // The caret is behind both, so what is typed next does not part them.
    assert_eq!((document.caret(), document.widest_line()), (at(0, 2), 2));
    assert!(document.insert("x"));
    assert_eq!(document.text(), "e\u{301}x!");
    // What was between a letter and an accent goes, and it is the same.
    let mut document = super::tests::document("ex\u{301}");
    document.move_to(at(0, 2), false);
    assert!(document.backspace());
    assert_eq!((document.caret(), document.widest_line()), (at(0, 2), 1));
    assert!(document.undo());
    assert_eq!((document.text().as_str(), document.caret()), ("ex\u{301}", at(0, 2)));
    assert!(document.redo());
    assert_eq!(document.caret(), at(0, 2));
}
