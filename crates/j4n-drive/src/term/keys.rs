//! Key names to the bytes a terminal program reads: `Enter`, `Esc`, `Tab`, `Backspace`, `Space`, the arrows (`Up`, `Down`, `Left`,
//! `Right`, in the application form when the program asked for it), `Home`, `End`, `PageUp`, `PageDown`, `Delete`, `F1`–`F4`, `C-x`
//! (control and a letter), and a single character as itself.

/// The bytes of one key name, or why it is not one.
pub fn encode(name: &str, app_cursor: bool) -> Result<Vec<u8>, String> {
    let arrow = |c: char| if app_cursor { format!("\x1bO{c}") } else { format!("\x1b[{c}") }.into_bytes();
    let b = match name {
        "Enter" | "Return" => b"\r".to_vec(),
        "Esc" | "Escape" => b"\x1b".to_vec(),
        "Tab" => b"\t".to_vec(),
        "Backspace" => b"\x7f".to_vec(),
        "Space" => b" ".to_vec(),
        "Up" => arrow('A'),
        "Down" => arrow('B'),
        "Right" => arrow('C'),
        "Left" => arrow('D'),
        "Home" => arrow('H'),
        "End" => arrow('F'),
        "PageUp" => b"\x1b[5~".to_vec(),
        "PageDown" => b"\x1b[6~".to_vec(),
        "Delete" => b"\x1b[3~".to_vec(),
        "F1" => b"\x1bOP".to_vec(),
        "F2" => b"\x1bOQ".to_vec(),
        "F3" => b"\x1bOR".to_vec(),
        "F4" => b"\x1bOS".to_vec(),
        _ => {
            let mut cs = name.chars();
            match (cs.next(), cs.next(), cs.next(), cs.next()) {
                (Some(c), None, _, _) => c.to_string().into_bytes(),
                (Some('C'), Some('-'), Some(c), None) if c.is_ascii_alphabetic() => vec![(c.to_ascii_lowercase() as u8) & 0x1f],
                _ => return Err(format!("`{}` is not a key name: Enter, Esc, Tab, Backspace, Space, Up, Down, Left, Right, Home, End, PageUp, PageDown, Delete, F1-F4, C-<letter>, or one character", name.chars().take(20).collect::<String>())),
            }
        }
    };
    Ok(b)
}
