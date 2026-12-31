//! Words for what went wrong: what happened, then what to do.

use mm_app::{Error, NumberedTitle};
use mm_domain::jobs::ErrorCode;
use mm_domain::tv::EpisodeNumber;

use crate::app::i18n::{t, tr};

pub fn error_text(error: &Error) -> String {
    match error {
        Error::NoRoots => t("error.no_folder").to_owned(),
        Error::RootUnreachable { path, code } => format!("{}: {}", path.display(), code_text(*code)),
        Error::RootOverlaps { path, library } => {
            tr("error.folder_overlaps", &[("path", &path.display()), ("name", library)])
        }
        Error::NotFound => t("error.gone").to_owned(),
        Error::NewerDatabase => t("error.newer_database").to_owned(),
        Error::InUse => t("error.in_use").to_owned(),
        Error::UnusableBackup => t("error.unusable_backup").to_owned(),
        Error::DataFolder(_) => t("error.data_folder").to_owned(),
        Error::BeforeUpdate(_) => t("error.before_update").to_owned(),
        Error::ForeignFolder => t("error.foreign_folder").to_owned(),
        Error::UnconfirmedServer => t("error.unconfirmed_server").to_owned(),
        Error::Secrets => t("error.secrets").to_owned(),
        Error::Database(_) => t("error.database").to_owned(),
        Error::Provider(error) => code_text(error.code()).to_owned(),
        Error::File(code) => code_text(*code).to_owned(),
        Error::Template(_) => t("error.template").to_owned(),
        Error::NoTitle => t("error.no_title").to_owned(),
        Error::OtherArtist => t("error.other_artist").to_owned(),
        Error::Locked => t("error.locked").to_owned(),
        Error::EpisodeLocked(NumberedTitle { number, title }) => {
            let number = number.map(|EpisodeNumber { season, episode }| format!("S{season:02}E{episode:02} "));
            tr("error.episode_locked", &[("episode", &format!("{}{title}", number.unwrap_or_default()))])
        }
        Error::NumberTaken(EpisodeNumber { season, episode }) => {
            tr("error.number_taken", &[("number", &format!("S{season:02}E{episode:02}"))])
        }
        Error::NoMatch => t("error.not_matched").to_owned(),
        Error::UnusedArtwork => t("error.unused_artwork").to_owned(),
        Error::OtherSync => t("error.other_sync").to_owned(),
        Error::NoServerUser => t("connect.user_none").to_owned(),
        Error::Stopped => t("error.stopped").to_owned(),
        Error::FilesChanged => t("error.files_changed").to_owned(),
        Error::ReadOnly => t("command.read_only").to_owned(),
        Error::NoOfflineLibrary => t("offline.none_there").to_owned(),
        Error::DamagedOfflineLibrary => t("offline.damaged").to_owned(),
        Error::FolderNotEmpty => t("offline.not_empty").to_owned(),
        Error::Internal => t("error.internal").to_owned(),
    }
}

pub fn code_text(code: ErrorCode) -> &'static str {
    match code {
        ErrorCode::NotFound => t("error.not_found"),
        ErrorCode::PermissionDenied => t("error.permission"),
        ErrorCode::DiskFull => t("error.disk_full"),
        ErrorCode::TargetExists => t("error.target_exists"),
        ErrorCode::Changed => t("error.changed"),
        ErrorCode::ChangedMeanwhile => t("error.changed_meanwhile"),
        ErrorCode::OthersLeft => t("error.others_left"),
        ErrorCode::Unclear => t("error.unclear"),
        ErrorCode::NotTrashed => t("error.not_trashed"),
        ErrorCode::TrashFailed => t("error.trash_failed"),
        ErrorCode::DeletedInPart => t("error.deleted_in_part"),
        ErrorCode::InTrash => t("error.in_trash"),
        ErrorCode::Missing => t("error.missing"),
        ErrorCode::InvalidPath => t("error.invalid_path"),
        ErrorCode::OtherFolder => t("merge.other_folder"),
        ErrorCode::LastVideo => t("versions.last_video"),
        ErrorCode::LinkedTo => t("versions.linked_to"),
        ErrorCode::IsDisc => t("versions.is_disc"),
        ErrorCode::InvalidData => t("error.invalid_data"),
        ErrorCode::NotAnArtist => t("error.not_an_artist"),
        ErrorCode::NoOwnFolder => t("error.no_own_folder"),
        ErrorCode::UnconfirmedServer => t("error.unconfirmed_server"),
        ErrorCode::ToolMissing => t("error.tool_missing"),
        ErrorCode::YtDlpMissing => t("error.ytdlp_missing"),
        ErrorCode::TrailerFailed => t("error.trailer_failed"),
        ErrorCode::NoTrailer => t("error.no_trailer"),
        ErrorCode::NoSubtitle => t("error.no_subtitle"),
        ErrorCode::NotProbed => t("error.not_probed"),
        ErrorCode::QuotaUsed => t("error.quota_used"),
        ErrorCode::Network => t("error.network"),
        ErrorCode::RateLimited => t("error.rate_limited"),
        ErrorCode::Unauthorized => t("error.unauthorized"),
        ErrorCode::AccountLimit => t("error.account_limit"),
        ErrorCode::UnknownFolders => t("error.unknown_folders"),
        ErrorCode::NoMatch => t("error.no_match"),
        ErrorCode::CommandFailed => t("error.command_failed"),
        ErrorCode::TimedOut => t("error.timed_out"),
        ErrorCode::LooksLikeOption => t("error.looks_like_option"),
        ErrorCode::TagsNotAllowed => t("tags.not_allowed"),
        ErrorCode::TagsRefused => t("tags.refused"),
        ErrorCode::CopyDiffers => t("tags.copy_differs"),
        ErrorCode::LeftBeside => t("tags.left_beside"),
        ErrorCode::TagsHalfWritten => t("tags.half_written"),
        ErrorCode::CopyBeside => t("tags.copy_beside"),
        ErrorCode::EndsEarly => t("error.ends_early"),
        ErrorCode::CannotCheck => t("error.cannot_check"),
        ErrorCode::Internal => t("error.internal"),
    }
}
