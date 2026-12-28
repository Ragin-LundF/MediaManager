//! Commands: programs of the user that get titles as arguments. What runs has to be allowed first.

use std::path::PathBuf;

use gpui_kit::component::input::{IndentInline, InputEvent, InputState, OutdentInline, Textarea, TextareaState};
use gpui_kit::{
    App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, PathPromptOptions,
    Render, Styled as _, Subscription, Window, div, px,
};
use mm_app::check_command;
use mm_domain::commands::{TimeLimit, UserCommand};

use super::edits::{change_settings, settings};
use super::row::SettingRow;
use crate::app::i18n::{number, t, tr};
use crate::ui::theme::theme;
use crate::ui::user_commands::{ask_to_allow, problem_text};
use crate::ui::widgets::confirm;
use crate::ui::widgets::controls::{PushButton, Segment, input, segments, select, toggle};

pub struct CommandsPane {
    /// Place in the settings of the command on the page.
    edited: usize,
    name: Entity<InputState>,
    program: Entity<InputState>,
    arguments: Entity<TextareaState>,
    _subscriptions: [Subscription; 3],
}

impl CommandsPane {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx));
        let program = cx.new(|cx| InputState::new(window, cx).placeholder("/usr/bin/open"));
        let arguments = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 12).placeholder("--\n{path}"));
        let subscriptions = [
            cx.subscribe(&name, |pane: &mut Self, _, event, cx| pane.follow(event, cx)),
            cx.subscribe(&program, |pane: &mut Self, _, event, cx| pane.follow(event, cx)),
            cx.subscribe(&arguments, |pane: &mut Self, _, event, cx| pane.follow(event, cx)),
        ];
        let mut pane = Self { edited: 0, name, program, arguments, _subscriptions: subscriptions };
        pane.open(0, window, cx);
        pane
    }

    fn command<'a>(&self, cx: &'a App) -> Option<&'a UserCommand> {
        settings(cx).commands.get(self.edited)
    }

    fn change(&self, edit: impl FnOnce(&mut UserCommand), cx: &mut App) {
        let edited = self.edited;
        change_settings(cx, |settings| {
            if let Some(command) = settings.commands.get_mut(edited) {
                edit(command);
            }
        });
    }

    fn open(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.edited = index;
        let command = self.command(cx).cloned().unwrap_or_default();
        self.name.update(cx, |input, cx| input.set_value(command.name, window, cx));
        self.program.update(cx, |input, cx| input.set_value(command.program.display().to_string(), window, cx));
        self.arguments.update(cx, |input, cx| input.set_value(command.arguments.join("\n"), window, cx));
        cx.notify();
    }

    fn follow(&mut self, event: &InputEvent, cx: &mut Context<Self>) {
        if matches!(event, InputEvent::Change) {
            self.save(cx);
        }
    }

    /// What is typed counts at once. Another program or other arguments need a new permission.
    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(command) = self.command(cx) else { return };
        let mut new = command.clone();
        let name = self.name.read(cx).value().trim().to_owned();
        if !name.is_empty() {
            new.name = name;
        }
        new.program = PathBuf::from(self.program.read(cx).value().trim());
        new.arguments = lines(&self.arguments.read(cx).value());
        new.is_allowed &= new.program == command.program && new.arguments == command.arguments;
        if new != *command {
            self.change(|command| *command = new, cx);
        }
        cx.notify();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let count = settings(cx).commands.len();
        let name = tr("settings.command_name", &[("n", &number(count + 1))]);
        change_settings(cx, |settings| settings.commands.push(UserCommand { name, ..UserCommand::default() }));
        self.open(count, window, cx);
        self.name.update(cx, |name, cx| name.focus(window, cx));
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let edited = self.edited;
        change_settings(cx, |settings| {
            if edited < settings.commands.len() {
                settings.commands.remove(edited);
            }
        });
        self.open(0, window, cx);
    }

    fn which(&self, cx: &mut Context<Self>) -> SettingRow {
        let key = "settings.user_command";
        let add = PushButton::new("add-command", t("settings.add_command"))
            .with_icon("plus")
            .on_click(cx.listener(|pane, _, window, cx| pane.add(window, cx)));
        let Some(command) = self.command(cx) else {
            return SettingRow::new(key).detail(t("settings.user_command_detail")).control(add);
        };
        let view = cx.entity();
        let choices = settings(cx).commands.iter().enumerate().map(|(index, command)| {
            let view = view.clone();
            Segment::new(command.name.clone(), index == self.edited, move |window, cx| {
                view.update(cx, |pane, cx| pane.open(index, window, cx));
            })
        });
        let choices = select("user-command", t(key), choices.collect(), cx);
        let title = tr("settings.delete_command_ask", &[("name", &command.name)]);
        let delete = PushButton::new("delete-command", t("settings.delete_command")).quiet().on_click(cx.listener(
            move |_, _, window, cx| {
                let view = cx.entity();
                confirm(
                    title.clone(),
                    t("settings.delete_command_text"),
                    t("settings.delete_command"),
                    true,
                    move |window, cx| view.update(cx, |pane, cx| pane.delete(window, cx)),
                    window,
                    cx,
                );
            },
        ));
        let name = div()
            .debug_selector(|| "command-name".into())
            .flex_1()
            .child(input(&self.name, cx).aria_label(t("settings.command_label")));
        SettingRow::new(key)
            .detail(t("settings.user_command_detail"))
            .control(div().flex().gap(px(8.)).child(choices).child(add))
            .below(div().flex().gap(px(8.)).child(name).child(delete))
    }

    fn program_row(&self, cx: &mut Context<Self>) -> SettingRow {
        let key = "settings.program";
        let choose = PushButton::new("choose-program", t("settings.choose"))
            .on_click(cx.listener(|_, _, window, cx| Self::choose_program(window, cx)));
        SettingRow::new(key)
            .detail(t("settings.program_detail"))
            .control(choose)
            .below(input(&self.program, cx).aria_label(t(key)))
    }

    fn choose_program(window: &mut Window, cx: &mut Context<Self>) {
        let options = PathPromptOptions { files: true, directories: false, multiple: false, prompt: None };
        let chosen = cx.prompt_for_paths(options);
        cx.spawn_in(window, async move |pane, cx| {
            // No answer means the same as cancelling.
            let path = chosen.await.ok().and_then(Result::ok).flatten().and_then(|paths| paths.into_iter().next());
            let Some(path) = path else { return };
            let _ = pane.update_in(cx, |pane, window, cx| {
                pane.program.update(cx, |input, cx| input.set_value(path.display().to_string(), window, cx));
                pane.save(cx);
            });
        })
        .detach();
    }

    fn arguments_row(&self, cx: &App) -> SettingRow {
        let key = "settings.arguments";
        let colors = &theme(cx).colors;
        let area = Textarea::new(&self.arguments)
            .bg(colors.surface_sunken)
            .border_color(colors.line_strong)
            .aria_label(t(key));
        SettingRow::new(key).detail(t("settings.arguments_detail")).below(
            div()
                // Tab leaves the text, as everywhere in a form.
                .capture_action(|_: &IndentInline, window, cx| {
                    window.focus_next(cx);
                    cx.stop_propagation();
                })
                .capture_action(|_: &OutdentInline, window, cx| {
                    window.focus_prev(cx);
                    cx.stop_propagation();
                })
                .child(area),
        )
    }

    fn limit_row(command: &UserCommand, cx: &mut Context<Self>) -> SettingRow {
        let key = "settings.time_limit";
        let (current, view) = (command.time_limit, cx.entity());
        let choice = |limit, key| {
            let view = view.clone();
            Segment::new(t(key), limit == current, move |_, cx| {
                view.update(cx, |pane, cx| pane.change(|command| command.time_limit = limit, cx));
            })
        };
        let choices = vec![
            choice(TimeLimit::OneMinute, "settings.limit_minute"),
            choice(TimeLimit::TenMinutes, "settings.limit_ten_minutes"),
            choice(TimeLimit::OneHour, "settings.limit_hour"),
            choice(TimeLimit::SixHours, "settings.limit_six_hours"),
        ];
        SettingRow::new(key).control(segments("time-limit", t(key), choices, cx))
    }

    fn follow_row(
        key: &'static str,
        is_on: bool,
        change: fn(&mut UserCommand, bool),
        cx: &mut Context<Self>,
    ) -> SettingRow {
        let view = cx.entity();
        let switch = toggle(key, t(key), is_on, cx)
            .on_change(move |on, _, cx| view.update(cx, |pane, cx| pane.change(|command| change(command, *on), cx)));
        SettingRow::new(key).detail(t("settings.follow_detail")).control(switch)
    }

    fn permission_row(command: &UserCommand) -> SettingRow {
        let row = SettingRow::new("settings.permission");
        if let Err(problem) = check_command(command) {
            return row.problem(Some(problem_text(&problem)));
        }
        if command.is_allowed {
            return row.detail(t("settings.is_allowed"));
        }
        let command = command.clone();
        let allow = PushButton::new("allow-command", t("settings.allow"))
            .primary()
            .on_click(move |_, window, cx| ask_to_allow(&command, |_, _, _| {}, window, cx));
        row.detail(t("settings.not_allowed")).control(allow)
    }
}

impl Render for CommandsPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().child(self.which(cx));
        let Some(command) = self.command(cx).cloned() else { return page };
        page.child(self.program_row(cx))
            .child(self.arguments_row(cx))
            .child(Self::permission_row(&command))
            .child(Self::limit_row(&command, cx))
            .child(Self::follow_row(
                "settings.after_match_run",
                command.after_match,
                |command, on| command.after_match = on,
                cx,
            ))
            .child(Self::follow_row(
                "settings.after_rename_run",
                command.after_rename,
                |command, on| command.after_rename = on,
                cx,
            ))
    }
}

/// Each line as it is; empty ones are no arguments.
fn lines(text: &str) -> Vec<String> {
    text.lines().filter(|line| !line.is_empty()).map(str::to_owned).collect()
}
