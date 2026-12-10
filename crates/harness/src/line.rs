use crate::setup::{Personality, Setup, Who};

pub fn sh_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', r#"'"'"'"#))
}

pub fn run_line(setup: &Setup, prompt: &str) -> String {
    let run = setup
        .headless()
        .map_or(setup.command.as_str(), |headless| headless.run.as_str());
    format!("{run} {}", sh_quote(prompt))
}

pub fn takes_personality(setup: &Setup) -> bool {
    setup
        .headless()
        .is_some_and(|headless| headless.personality.is_some())
}

/// `words` as a TOML basic string, quotes included: what a `-c key=value` override parses as a string. Backslash, the double
/// quote and every control character (and DEL) are escaped; everything else, unicode too, is kept as it is. Each escape is
/// JSON's too, so the same text is a JSON string, as Muse reads its `-c` values.
pub fn toml_string(words: &str) -> String {
    let mut out = String::with_capacity(words.len() + 2);
    out.push('"');
    for c in words.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                out.push_str(&format!("\\u{:04X}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn task_line(
    setup: &Setup,
    prompt: &str,
    folder: &str,
    model: Option<&str>,
    personality: Option<&str>,
) -> String {
    task_line_on(
        cfg!(target_os = "linux"),
        setup,
        prompt,
        folder,
        model,
        personality,
    )
}

/// `task_line` for `who`: a harness that keeps its own history is told which agent and person (room) it answers.
pub fn task_line_for(
    setup: &Setup,
    prompt: &str,
    folder: &str,
    model: Option<&str>,
    personality: Option<&str>,
    who: &Who,
) -> String {
    task_line_as(
        cfg!(target_os = "linux"),
        setup,
        prompt,
        folder,
        model,
        personality,
        who,
    )
}

/// `task_line` as it is on Linux (`linux`) or elsewhere: only Linux reads an `EnvFile` personality from the held file.
pub fn task_line_on(
    linux: bool,
    setup: &Setup,
    prompt: &str,
    folder: &str,
    model: Option<&str>,
    personality: Option<&str>,
) -> String {
    task_line_as(
        linux,
        setup,
        prompt,
        folder,
        model,
        personality,
        &Who::default(),
    )
}

pub fn task_line_as(
    linux: bool,
    setup: &Setup,
    prompt: &str,
    folder: &str,
    model: Option<&str>,
    personality: Option<&str>,
    who: &Who,
) -> String {
    let start = format!("cd {} && ", sh_quote(folder));
    let Some(headless) = setup.headless() else {
        return format!("{start}exec {}", run_line(setup, prompt));
    };
    let given = personality.filter(|words| !words.is_empty() && takes_personality(setup));
    let held = match (given, &headless.personality) {
        (Some(words), Some(Personality::EnvFile { name, value })) => Some((words, name, value)),
        _ => None,
    };
    let (prompt, held) = match held {
        Some((words, _, _)) if !linux => (format!("{words}\n\n{prompt}"), None),
        held => (prompt.to_string(), held),
    };
    let hold = held.map_or(String::new(), |(words, _, _)| {
        format!(
            r#"f=$(mktemp) && printf '%s' {} > "$f" && exec 3< "$f" && rm -f "$f" && "#,
            sh_quote(words)
        )
    });
    let env = [
        headless.env.clone(),
        given.and_then(|words| match &headless.personality {
            Some(Personality::Env(name)) => Some(format!("{name}={}", sh_quote(words))),
            _ => None,
        }),
        held.map(|(_, name, value)| format!("{name}={}", sh_quote(value))),
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    let flag = match (given, &headless.personality) {
        (Some(words), Some(Personality::Flag(name))) => format!(" {name} {}", sh_quote(words)),
        (Some(words), Some(Personality::Config(key))) => {
            format!(" -c {}", sh_quote(&format!("{key}={}", toml_string(words))))
        }
        _ => String::new(),
    };
    let named = match model {
        Some(model) if !model.is_empty() && !headless.no_model => {
            format!(" --model {}", sh_quote(model))
        }
        _ => String::new(),
    };
    let named_who = headless.who.as_ref().map_or(String::new(), |flags| {
        [
            (&flags.agent, &who.agent),
            (&flags.person, &who.person),
            (&flags.time_zone, &who.time_zone),
        ]
        .into_iter()
        .filter_map(|(flag, value)| {
            value
                .as_deref()
                .filter(|value| !value.is_empty())
                .map(|value| format!(" {flag} {}", sh_quote(value)))
        })
        .collect()
    });
    let env = if env.is_empty() {
        env
    } else {
        format!("env {env} ")
    };
    format!(
        "{start}{hold}exec {env}{} {}{named}{flag}{named_who}",
        run_line(setup, &prompt),
        headless.flags
    )
}
