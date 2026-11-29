pub fn cli_literal_argv(command: &str) -> Option<Vec<String>> {
    if command.len() > 8192
        || command.contains([
            '\0', '\r', '\n', '\t', '\\', '\'', '$', '`', '%', '!', '~', '*', '?', '[', ']', '{',
            '}', ';', '&', '|', '<', '>', '(', ')', '#', '^',
        ])
    {
        return None;
    }
    let mut argv = Vec::new();
    let mut token = String::new();
    let mut quoted = false;
    let mut active = false;
    for ch in command.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                active = true;
            }
            ' ' if !quoted => {
                if active {
                    argv.push(std::mem::take(&mut token));
                    active = false;
                }
            }
            _ => {
                if ch.is_whitespace() && ch != ' ' {
                    return None;
                }
                token.push(ch);
                active = true;
            }
        }
    }
    if quoted {
        return None;
    }
    if active {
        argv.push(token);
    }
    if argv.len() > 128
        || argv.first().is_some_and(|value| value.contains('='))
        || !super::is_valid_argv_command(&argv)
    {
        return None;
    }
    Some(argv)
}
