use super::ShellKind;

#[derive(Clone, Copy)]
pub(super) struct InteractiveArgs {
    pub switches: &'static [&'static str],
    pub required: &'static [&'static str],
    pub optional: &'static [&'static str],
    pub multiple: &'static [&'static str],
    pub subcommands: &'static [&'static str],
    pub positional_prompts: bool,
    pub required_accepts_dash: bool,
    pub text_mode: bool,
    pub end_options: bool,
}

impl InteractiveArgs {
    pub const EMPTY: Self = Self {
        switches: &[],
        required: &[],
        optional: &[],
        multiple: &[],
        subcommands: &[],
        positional_prompts: false,
        required_accepts_dash: false,
        text_mode: false,
        end_options: false,
    };

    pub fn append(self, out: &mut String, shell: ShellKind) {
        let (start, scan, end) = match shell {
            ShellKind::Pwsh => (
                "    if ($kisekiInteractive) {\n        $kisekiState = 'scan'\n        :kisekiArgs foreach ($kisekiArg in $args) {\n            switch -CaseSensitive -Wildcard (\"${kisekiState}:$kisekiArg\") {\n",
                "            }\n            switch -CaseSensitive -Wildcard ([string]$kisekiArg) {\n",
                "            }\n        }\n        if ($kisekiState -in 'required', 'first', 'mode') { $kisekiInteractive = $false }\n    }\n",
            ),
            ShellKind::Fish => (
                "  if test $_kiseki_interactive -eq 1\n    set -l _kiseki_state scan\n    for _kiseki_arg in $argv\n      switch \"$_kiseki_state:$_kiseki_arg\"\n",
                "      end\n      switch \"$_kiseki_arg\"\n",
                "      end\n    end\n    if contains -- $_kiseki_state required first mode\n      set _kiseki_interactive 0\n    end\n  end\n",
            ),
            ShellKind::Bash | ShellKind::Zsh => (
                "  if (( _kiseki_interactive )); then\n    local _kiseki_state=scan\n    for _kiseki_arg in \"$@\"; do\n      case \"${_kiseki_state}:$_kiseki_arg\" in\n",
                "      esac\n      case \"$_kiseki_arg\" in\n",
                "      esac\n    done\n    case $_kiseki_state in required|first|mode) _kiseki_interactive=0 ;; esac\n  fi\n",
            ),
        };
        out.push_str(start);
        let mut rule = |patterns: &[&str], action| append_case(out, shell, patterns, action);
        use Action::{Bypass, Finish, ScanFlag, State};
        if !self.required.is_empty() {
            if !self.required_accepts_dash {
                rule(&["required:-*"], Bypass);
            }
            rule(&["required:*"], State("scan"));
        }
        if !self.multiple.is_empty() {
            rule(&["first:-*"], Bypass);
            rule(&["first:*"], State("many"));
            rule(&["many:-*"], ScanFlag);
            rule(&["many:*"], State("many"));
        }
        if !self.optional.is_empty() {
            rule(&["optional:-*"], ScanFlag);
            rule(&["optional:*"], State("scan"));
        }
        if self.text_mode {
            rule(&["mode:text"], State("scan"));
            rule(&["mode:*"], Bypass);
        }
        if self.end_options && !self.subcommands.is_empty() {
            let reserved: Vec<_> = self
                .subcommands
                .iter()
                .map(|cmd| format!("positional:{cmd}"))
                .collect();
            let reserved: Vec<_> = reserved.iter().map(String::as_str).collect();
            rule(&reserved, Bypass);
            rule(&["positional:*"], Finish);
        }
        out.push_str(scan);
        let mut rule = |patterns: &[&str], action| append_case(out, shell, patterns, action);
        if self.text_mode {
            rule(&["--mode"], State("mode"));
        }
        if self.end_options {
            rule(
                &["--"],
                if self.subcommands.is_empty() {
                    Finish
                } else {
                    State("positional")
                },
            );
        }
        for (flags, state) in [
            (self.required, "required"),
            (self.optional, "optional"),
            (self.multiple, "first"),
            (self.switches, "scan"),
        ] {
            rule(flags, State(state));
        }
        let attached: Vec<_> = self
            .required
            .iter()
            .chain(self.optional)
            .chain(self.multiple)
            .filter(|flag| flag.starts_with("--"))
            .map(|flag| format!("{flag}=*"))
            .collect();
        let attached: Vec<_> = attached.iter().map(String::as_str).collect();
        rule(&attached, State("scan"));
        rule(&["-*"], Bypass);
        rule(self.subcommands, Bypass);
        rule(
            &["*"],
            if self.positional_prompts {
                State("scan")
            } else {
                Bypass
            },
        );
        out.push_str(end);
    }
}

#[derive(Clone, Copy)]
enum Action {
    State(&'static str),
    ScanFlag,
    Finish,
    Bypass,
}

fn append_case(out: &mut String, shell: ShellKind, patterns: &[&str], action: Action) {
    if patterns.is_empty() {
        return;
    }
    match shell {
        ShellKind::Pwsh => {
            let body = match action {
                Action::State(state) => format!("$kisekiState = '{state}'; continue kisekiArgs"),
                Action::ScanFlag => "break".into(),
                Action::Finish => "$kisekiState = 'scan'; break kisekiArgs".into(),
                Action::Bypass => "$kisekiInteractive = $false; break kisekiArgs".into(),
            };
            for pattern in patterns {
                out.push_str(&format!("                '{pattern}' {{ {body} }}\n"));
            }
        }
        ShellKind::Fish => {
            let body = match action {
                Action::State(state) => format!("set _kiseki_state {state}\n          continue"),
                Action::ScanFlag => "true".into(),
                Action::Finish => "set _kiseki_state scan\n          break".into(),
                Action::Bypass => "set _kiseki_interactive 0\n          break".into(),
            };
            out.push_str(&format!(
                "        case '{}'\n          {body}\n",
                patterns.join("' '")
            ));
        }
        ShellKind::Bash | ShellKind::Zsh => {
            let body = match action {
                Action::State(state) => format!("_kiseki_state={state}; continue"),
                Action::ScanFlag => ":".into(),
                Action::Finish => "_kiseki_state=scan; break".into(),
                Action::Bypass => "_kiseki_interactive=0; break".into(),
            };
            out.push_str(&format!("        {}) {body} ;;\n", patterns.join("|")));
        }
    }
}
