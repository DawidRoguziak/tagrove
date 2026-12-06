//! The grammar of the commands of `gpui:control› (port of `validateRequest›, `parseStartArguments›
//! and the helpers around them in `gpui-control-support.js›): which commands exist, how many
//! arguments each takes, the options of `start›, the timeouts of a launch, session IDs and the
//! length of the control socket's path. Nothing here starts a process.

use serde_json::Value;

use super::{
    dialog::parse_dialog,
    input::{expand_targets, parse_input, parse_target_name, Point},
    invalid, utf16_len,
    wait::parse_wait,
};
use crate::scenarios::validate_scenario_id;

/// How long the application may take to become idle after an input and after a launch.
pub const IDLE_TIMEOUT_MS: u64 = 20_000;
pub const IDLE_TIMEOUT_MAX_MS: u64 = 120_000;

/// The commands of the client, each with its fewest and most arguments.
pub const COMMAND_ARITIES: [(&str, usize, usize); 21] = [
    ("doctor", 0, 0),
    ("scenario", 1, 1),
    ("restart", 0, 1),
    ("screenshot", 0, 0),
    ("logs", 0, 0),
    ("stop", 0, 0),
    ("probe", 0, 0),
    ("wait", 1, 3),
    ("dialog", 1, 8),
    ("locate", 1, 1),
    ("halt", 0, 0),
    ("move", 1, 2),
    ("click", 1, 5),
    ("dblclick", 1, 3),
    ("modclick", 3, 4),
    ("press", 2, 3),
    ("release", 0, 1),
    ("drag", 2, 7),
    ("wheel", 3, 4),
    ("keys", 1, 6),
    ("type", 1, 1),
];

/// The arities of the pointer commands that may name targets, with their points as pixels.
const POINT_ARITIES: [(&str, usize, usize); 4] = [
    ("move", 2, 2),
    ("click", 2, 5),
    ("dblclick", 2, 3),
    ("drag", 4, 7),
];

/// The commands that send input to the window. Each one goes through xdotool on the session's
/// private display and returns once the application says it is idle again.
pub const INPUT_COMMANDS: [&str; 10] = [
    "move", "click", "dblclick", "modclick", "press", "release", "drag", "wheel", "keys", "type",
];

/// The longest argument of a command, in UTF-16 units.
const ARGUMENT_MAX: usize = 256;

/// The fewest and most arguments of `command›; `None› for a word that is no command.
pub fn arity(command: &str) -> Option<(usize, usize)> {
    COMMAND_ARITIES
        .iter()
        .find(|(name, _, _)| *name == command)
        .map(|(_, least, most)| (*least, *most))
}

/// A request of a client: a command and its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub command: String,
    pub args: Vec<String>,
}

/// The request in `value› (what a client wrote to the socket), or why it is refused. Anything
/// that is not an object with a known `command› and a list of strings as `args› is refused.
pub fn validate_request(value: &Value) -> Result<Request, String> {
    let command = value.get("command").and_then(Value::as_str);
    let args = value.get("args").and_then(Value::as_array);
    let (Some(command), Some(args)) = (command, args) else {
        return Err(invalid(""));
    };
    let Some(args) = args
        .iter()
        .map(|arg| arg.as_str().map(str::to_owned))
        .collect::<Option<Vec<String>>>()
    else {
        return Err(invalid(""));
    };
    validate_command(command, &args)?;
    Ok(Request {
        command: command.to_owned(),
        args,
    })
}

/// Whether `command› with `args› is a documented form.
pub fn validate_command(command: &str, args: &[String]) -> Result<(), String> {
    let Some((least, most)) = arity(command) else {
        return Err(invalid(""));
    };
    if args.len() < least
        || args.len() > most
        || args.iter().any(|arg| utf16_len(arg) > ARGUMENT_MAX)
    {
        return Err(invalid(""));
    }
    match command {
        "scenario" => {
            validate_scenario_id(&args[0])?;
        }
        "restart" => {
            parse_launch_timeout(args.first().map(String::as_str))?;
        }
        "wait" => {
            parse_wait(args)?;
        }
        "dialog" => {
            parse_dialog(args)?;
        }
        "locate" => {
            parse_target_name(&args[0])?;
        }
        _ => {}
    }
    // A named target stands for a point of the window until the application says where it is;
    // with its points written out the command has the arity of one written with pixels.
    if INPUT_COMMANDS.contains(&command) {
        let expanded = expand_targets(command, args, &mut |_| Point { x: 0, y: 0 })?;
        if let Some((_, least, most)) = POINT_ARITIES.iter().find(|(name, _, _)| *name == command) {
            if expanded.len() < *least || expanded.len() > *most {
                return Err(invalid(""));
            }
        }
        parse_input(command, &expanded)?;
    }
    Ok(())
}

/// A whole number written with `-› and one to six ASCII digits, within `min› and `max›.
/// `None› (the argument is missing) is not a number.
pub fn integer(text: Option<&str>, name: &str, min: i64, max: i64) -> Result<i64, String> {
    let text = text.unwrap_or("");
    let digits = text.strip_prefix('-').unwrap_or(text);
    if !(1..=6).contains(&digits.len()) || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid(&format!("{name} is a whole number")));
    }
    let value: i64 = text
        .parse()
        .map_err(|_| invalid(&format!("{name} is a whole number")))?;
    if value < min || value > max {
        return Err(invalid(&format!("{name} is from {min} to {max}")));
    }
    Ok(value)
}

/// How long a launch may take until the application says it is idle: the default of every
/// command, or what a measurement session asks for (a library that takes longer to show).
pub fn parse_launch_timeout(text: Option<&str>) -> Result<u64, String> {
    match text {
        None => Ok(IDLE_TIMEOUT_MS),
        Some(_) => integer(
            text,
            "timeoutMs",
            IDLE_TIMEOUT_MS as i64,
            IDLE_TIMEOUT_MAX_MS as i64,
        )
        .map(|value| value as u64),
    }
}

/// The wait of a `restart›: the timeout it names, else the one the session was started with
/// (`--launch-timeout›), as a `scenario› launch has.
pub fn restart_timeout(text: Option<&str>, session_timeout_ms: u64) -> Result<u64, String> {
    match text {
        None => Ok(session_timeout_ms),
        Some(_) => parse_launch_timeout(text),
    }
}

/// The options of `start›.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartOptions {
    pub scenario: Option<String>,
    pub release: bool,
    pub frame_log: bool,
    pub launch_timeout_ms: u64,
}

/// `start› takes nothing, or any of: `--scenario <id>› to launch the application in that state
/// at once, and the three options of a measurement session, `--release› (the optimized build
/// of the same profile), `--frame-log› (the application writes its frame log into the
/// evidence folder) and `--launch-timeout <ms>› (a longer wait for the first idle than the
/// default). Each option at most once.
pub fn parse_start_arguments(args: &[String]) -> Result<StartOptions, String> {
    let mut options = StartOptions {
        scenario: None,
        release: false,
        frame_log: false,
        launch_timeout_ms: IDLE_TIMEOUT_MS,
    };
    let refuse =
        || invalid("start takes --scenario <id>, --release, --frame-log and --launch-timeout <ms>");
    let mut seen: Vec<&str> = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let flag = args[index].as_str();
        if seen.contains(&flag) {
            return Err(refuse());
        }
        seen.push(flag);
        let has_value = index + 1 < args.len();
        match flag {
            "--release" => options.release = true,
            "--frame-log" => options.frame_log = true,
            "--scenario" if has_value => {
                index += 1;
                options.scenario = Some(validate_scenario_id(&args[index])?.to_owned());
            }
            "--launch-timeout" if has_value => {
                index += 1;
                options.launch_timeout_ms = parse_launch_timeout(Some(&args[index]))?;
            }
            _ => return Err(refuse()),
        }
        index += 1;
    }
    Ok(options)
}

/// A session ID is what `start› printed: 32 lower-case hexadecimal digits, never a path.
pub fn validate_session_id(id: Option<&str>) -> Result<&str, String> {
    match id {
        Some(id)
            if id.len() == 32
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)) =>
        {
            Ok(id)
        }
        _ => Err("Expected a session ID from start.".to_owned()),
    }
}

/// A Linux `sockaddr_un› path holds 108 bytes including the terminating NUL.
pub const SOCKET_PATH_LIMIT: usize = 107;

/// `socket_path› when it fits `sockaddr_un›; the limit counts bytes, not characters.
pub fn validate_socket_path(socket_path: &str) -> Result<&str, String> {
    let bytes = socket_path.len();
    if bytes > SOCKET_PATH_LIMIT {
        return Err(format!(
            "The control socket path is {bytes} bytes; Linux allows {SOCKET_PATH_LIMIT}. Start with a shorter TMPDIR."
        ));
    }
    Ok(socket_path)
}

#[cfg(test)]
mod tests;
