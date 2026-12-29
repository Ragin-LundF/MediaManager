//! Subtitles from OpenSubtitles.com, with the user's own key and account.

mod hash;
mod place;

use std::path::Path;
use std::sync::Arc;

use mm_domain::files::{MediaFile, SubtitleTags};
use mm_domain::ids::{ItemRef, JobId, LibraryId, MediaFileId};
use mm_domain::jobs::{ErrorCode, JobKind};
use mm_domain::languages::{is_wanted_language, to_subtitle_language};
use mm_providers::{OpenSubtitles, ProviderError, SubtitleHit, SubtitleQuery, SubtitleQuota};

use crate::app::Core;
use crate::items::{Scope, Target, label_of, problem, targets, videos};
use crate::jobs::{Connection, JobContext, Stop};
use crate::preview::with_files;
use crate::retry::{self, Task};
use crate::series::Series;
use crate::settings::Secret;
use crate::{App, AppEvent, Error, Files, Reply, Result};
use place::Video;

impl App {
    /// The subtitles that OpenSubtitles.com has for a video of a movie or episode, the best ones first. An empty list
    /// of `languages` stands for those of [`Self::subtitle_languages`].
    pub fn subtitles(&self, item: ItemRef, video: MediaFileId, languages: Vec<String>) -> Reply<Vec<SubtitleHit>> {
        self.run(move |core| {
            let video = Video::load(core, item, video)?;
            let languages = if languages.is_empty() { languages_of(&video.scope) } else { languages };
            Ok(core.jobs.runtime().block_on(client(core)?.search(&video.query(languages)))?)
        })
    }

    /// The languages the user wants subtitles in: those of the settings, or the one of the library.
    pub fn subtitle_languages(&self, library: LibraryId) -> Reply<Vec<String>> {
        self.run(move |core| Ok(languages_of(&Scope::load(&core.store, library)?)))
    }

    /// Saves a subtitle next to its video. An old one with the same name goes to the trash. Gives how many downloads
    /// the account has left today, or `None` when the server does not say so. A preview downloads nothing.
    pub fn set_subtitle(
        &self,
        item: ItemRef,
        video: MediaFileId,
        hit: SubtitleHit,
        files: Files,
    ) -> Reply<Option<u32>> {
        self.run(move |core| {
            let tags = tags_of(&hit);
            if files.is_preview() {
                let save = |core: &Core| Video::load(core, item, video)?.save(core, &tags, &[]);
                return with_files(core, &files, item, save).map(|_| None);
            }
            // Kept for another try after a change, because each download counts.
            let answer = files.answer(|| core.jobs.runtime().block_on(download(core, &client(core)?, hit.file))?)?;
            let (content, left) = &*answer;
            let saved = with_files(core, &files, item, |core| {
                let video = Video::load(core, item, video)?;
                video.save(core, &tags, content)?;
                core.events.send(AppEvent::ItemsChanged(video.scope.library.id));
                Ok::<_, Error>(())
            });
            saved?.ok_or(Error::FilesChanged)?;
            Ok(*left)
        })
    }

    /// What the account may still load today. It also tells whether the key and the account work.
    pub fn subtitle_quota(&self) -> Reply<SubtitleQuota> {
        self.run(|core| Ok(core.jobs.runtime().block_on(client(core)?.quota())?))
    }

    /// Gets the subtitles that the videos of these items lack, in the wanted languages: neither a file next to the
    /// video nor a track in it has the language. Only what was made for the file or the title is taken, and no
    /// translation by a machine. Videos that `ffprobe` has not read are left out. Files that are there stay. It ends when the account has no downloads left.
    pub fn start_subtitles(&self, library: LibraryId, items: Vec<ItemRef>) -> JobId {
        start(&self.core, library, items, None)
    }
}

/// `failed`: only those of `items` that had problems.
pub(crate) fn start(core: &Arc<Core>, library: LibraryId, items: Vec<ItemRef>, failed: Option<Vec<ItemRef>>) -> JobId {
    let task = Task::Subtitles(library, items.clone());
    let shared = Arc::clone(core);
    let id = core.jobs.start(JobKind::Subtitles, Some(library), move |job| {
        let core = &*shared.for_job(job);
        let client = client(core).map_err(|error| Stop::from_error("OpenSubtitles.com", &error))?;
        let mut work = Vec::new();
        for target in targets(&core.store, &retry::only(&core.store, items, failed)?)? {
            work.extend(videos_of(core, &target)?);
        }
        job.set_progress(0, u32::try_from(work.len()).ok(), String::new);
        let filler = Filler { core, client, job, connection: Connection::new(job) };
        for (item, video, is_shared) in work {
            job.check()?;
            let label = label_of(&core.store, item);
            job.guard(&label, || filler.fill(item, video, is_shared, &label)).transpose()?;
            job.advance(|| label);
        }
        Ok(())
    });
    core.jobs.keep_task(id, task);
    id
}

/// The key alone can search; downloads need the account too.
fn client(core: &Core) -> Result<OpenSubtitles> {
    let mut secrets = core.secrets.get(&Secret::Subtitles.name())?.ok_or(ProviderError::MissingKey)?;
    if let Some(account) = core.secrets.get(&Secret::SubtitleAccount.name())? {
        secrets = format!("{secrets} {account}");
    }
    Ok(core.services.subtitles(&secrets)?)
}

fn languages_of(scope: &Scope) -> Vec<String> {
    let wanted = &scope.settings.subtitles.languages;
    if wanted.is_empty() { vec![to_subtitle_language(&scope.library.metadata_language)] } else { wanted.clone() }
}

fn tags_of(hit: &SubtitleHit) -> SubtitleTags {
    SubtitleTags { language: Some(hit.language.clone()), forced: hit.is_forced, sdh: hit.is_sdh }
}

/// The text of a subtitle and how many downloads are left, if known.
async fn download(
    core: &Core,
    client: &OpenSubtitles,
    file: u64,
) -> std::result::Result<Result<(Vec<u8>, Option<u32>)>, ProviderError> {
    let (link, left) = client.link(file).await?;
    let content = core.services.download_subtitle(&link).await;
    Ok(content.map(|content| (content, left)).map_err(Error::from))
}

/// One entry for each file, and whether several episodes share it.
pub(crate) fn videos_of(core: &Core, target: &Target) -> mm_store::Result<Vec<(ItemRef, MediaFileId, bool)>> {
    Ok(match target {
        Target::Movie(id) => {
            let movie = core.store.movie(*id)?;
            let files = movie.iter().flat_map(|movie| videos(&movie.files));
            files.map(|video| (ItemRef::Movie(*id), video.id, false)).collect()
        }
        Target::Show(id, picked) => {
            let Some(series) = Series::load(&core.store, *id)? else { return Ok(Vec::new()) };
            let picked = series.resolve(picked);
            let mut found = Vec::new();
            for group in series.groups() {
                if group.iter().any(|index| picked.episodes.contains(&series.episodes[*index].id)) {
                    let first = &series.episodes[group[0]];
                    let is_shared = |path: &Path| {
                        group[1..]
                            .iter()
                            .any(|index| series.episodes[*index].files.iter().any(|file| file.path == path))
                    };
                    let entry = |video: &MediaFile| (ItemRef::Episode(first.id), video.id, is_shared(&video.path));
                    found.extend(videos(&first.files).map(entry));
                }
            }
            found
        }
        Target::Set(_) | Target::Album(_) | Target::Artist(_) => Vec::new(),
    })
}

struct Filler<'a> {
    core: &'a Core,
    client: OpenSubtitles,
    job: &'a JobContext,
    connection: Connection<'a>,
}

impl Filler<'_> {
    /// `is_shared`: several episodes are in the file.
    fn fill(&self, item: ItemRef, video: MediaFileId, is_shared: bool, label: &str) -> std::result::Result<(), Stop> {
        let loaded = Video::load(self.core, item, video);
        let wanted = loaded.map(|video| {
            let missing = languages_of(&video.scope).into_iter().filter(|language| !video.has(self.core, language));
            (missing.collect::<Vec<_>>(), video)
        });
        let (missing, video) = match wanted {
            // The subtitles of a disc are in it.
            Ok((missing, video)) if missing.is_empty() || video.is_disc => return Ok(()),
            Ok(wanted) => wanted,
            Err(error) => return self.failed(item, label, &error),
        };
        // It may have them inside, and each download counts.
        if video.file.info.is_none() {
            return self.failed(item, label, &Error::File(ErrorCode::NotProbed));
        }
        // By its title alone, it could be that of another one.
        let mut query = SubtitleQuery { title: String::new(), ..video.query(missing.clone()) };
        // What was made for a whole film or one episode does not fit these, so only the content of the file counts.
        let is_exact = is_shared || video.is_part() || query.is_episode && query.episode.is_none();
        if is_exact {
            if query.hash.is_none() {
                return self.failed(item, label, &Error::File(ErrorCode::NoSubtitle));
            }
            (query.ids, query.episode) = (Vec::new(), None);
        }
        let hits = match self.connection.ask(|| self.client.search(&query), is_offline)? {
            Ok(hits) => hits,
            Err(error) => return self.failed(item, label, &error.into()),
        };
        for language in missing {
            // The one before can be of this language too: `pt-BR` is also `pt`.
            if Video::load(self.core, item, video.file.id).is_ok_and(|now| now.has(self.core, &language)) {
                continue;
            }
            let fits = |hit: &&SubtitleHit| {
                is_wanted_language(&language, &hit.language)
                    && !hit.is_forced
                    && !hit.is_machine_made
                    && (hit.fits_file || !is_exact)
            };
            let best = hits.iter().filter(fits).min_by_key(|hit| (!hit.fits_file, hit.is_sdh));
            let result = match best {
                Some(hit) => self.save(&video, hit)?,
                None => Err(Error::File(ErrorCode::NoSubtitle)),
            };
            if let Err(error) = result {
                self.failed(item, label, &error)?;
            }
        }
        Ok(())
    }

    /// The outer result is about the job, the inner one about this subtitle.
    fn save(&self, video: &Video, hit: &SubtitleHit) -> std::result::Result<Result<()>, Stop> {
        let core = self.core;
        let content = match self.job.wait(download(core, &self.client, hit.file))? {
            Ok(Ok((content, _))) => content,
            Ok(Err(error)) => return Ok(Err(error)),
            Err(error) => return Ok(Err(error.into())),
        };
        let saved = with_files(core, &Files::Write, video.item, |core| {
            let video = Video::load(core, video.item, video.file.id)?;
            // Somebody else may have been faster.
            if video.has(core, &hit.language) { Ok(()) } else { video.save(core, &tags_of(hit), &content) }
        });
        self.job.items_changed(video.scope.library.id);
        Ok(saved.map(drop))
    }

    /// Notes the problem of one video. Those of the account end the job, because the others would have them too.
    fn failed(&self, item: ItemRef, label: &str, error: &Error) -> std::result::Result<(), Stop> {
        use ProviderError as P;
        if let Error::Provider(P::MissingKey | P::RejectedKey | P::QuotaUsed | P::RateLimited) = error {
            return Err(Stop::from_error(label, error));
        }
        let code = match error {
            Error::File(code) => *code,
            Error::Provider(error) => error.code(),
            Error::NotFound => ErrorCode::NotFound,
            _ => ErrorCode::Internal,
        };
        self.job.report(problem(item, label, code));
        Ok(())
    }
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "`Connection::ask` hands out references")]
fn is_offline(error: &ProviderError) -> bool {
    matches!(error, ProviderError::Offline)
}

fn stem_of(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}
