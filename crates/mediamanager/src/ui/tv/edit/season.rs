use std::rc::Rc;

use gpui_kit::App;
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::LibraryId;
use mm_domain::locks::LockableField as Lock;
use mm_domain::tv::Season;

use super::{changed_text, picture};
use crate::app::backend;
use crate::app::edit_values::{self as values, Problem, optional};
use crate::ui::edit::fields::{IDS, apply_changes, line, long, rows, short};
use crate::ui::edit::{Saved, Setup};
use crate::ui::widgets::form::{FieldId, Group, Value};
use crate::ui::widgets::media::image_of;

pub fn setup(season: Season, library: LibraryId, cx: &App) -> Setup {
    let data = &season.metadata;
    let fields = vec![
        line("title", "field.title", Some(Lock::Title), Some(&data.title)).hint("tv.season_title_hint"),
        long("plot", "field.plot", Some(Lock::Plot), data.plot.as_deref()),
        short("first_aired", "tv.aired", Some(Lock::ReleaseDate), data.first_aired.map(values::date_text)),
        rows("ids", "field.ids", IDS, Lock::ExternalIds, values::id_rows(&data.ids)),
    ];
    Setup {
        library,
        groups: vec![Group { title: "tv.season_title", fields }],
        locked: Some(season.locked.clone()),
        picture: picture(image_of(&season.files, ArtworkKind::Poster), 1.5, season.show_id),
        changed: changed_text(library, cx),
        saved: "form.saved",
        count: 1,
        save: Rc::new(move |changes, locked, _, cx| {
            let mut after = apply_changes(season.clone(), changes, set)?;
            after.locked = locked.unwrap_or(after.locked);
            let saving = backend::save_season(season.clone(), after, cx);
            Ok(cx.spawn(async move |_| Ok(Saved { problems: saving.await?.problems, next: None })))
        }),
    }
}

fn set(season: &mut Season, id: FieldId, value: Value) -> Result<(), Problem> {
    let data = &mut season.metadata;
    match (id, value) {
        ("title", Value::Text(text)) => data.title = text,
        ("plot", Value::Text(text)) => data.plot = optional(text),
        ("first_aired", Value::Text(text)) => data.first_aired = values::date(&text)?,
        ("ids", Value::Rows(rows)) => data.ids = values::ids(rows)?,
        _ => unreachable!("no field {id}"),
    }
    Ok(())
}
