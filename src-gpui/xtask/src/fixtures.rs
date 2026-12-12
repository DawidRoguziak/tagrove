//! Synthetic media for the seeds: the control PNGs (copies of the packaging icons) and the
//! playable GIF and MP4s that ffmpeg encodes (port of `e2e/fixtures.js`). Callers own the
//! destination directory and its cleanup, also on failure.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex, OnceLock},
};

use crate::fsx;

/// The icons the PNG fixtures are copied from.
pub fn icons_directory(repo: &Path) -> PathBuf {
    repo.join("packaging/linux/icons")
}

/// Copies `count` PNGs into `root` as `<prefix>-<n>.png`, taking the icons in the byte order of
/// their names (the order `fs.readdir` gave) and round again when there are fewer icons.
pub fn copy_png_fixtures(
    icons: &Path,
    root: &Path,
    prefix: &str,
    count: usize,
) -> Result<(), String> {
    let sources: Vec<String> = fsx::read_names(icons)
        .map_err(|error| fsx::node_message(&error, "scandir", icons))?
        .into_iter()
        .filter(|name| name.to_lowercase().ends_with(".png"))
        .collect();
    if sources.is_empty() {
        return Err("Cannot seed media: no PNG source files found.".to_owned());
    }
    for index in 0..count {
        let from = icons.join(&sources[index % sources.len()]);
        let to = root.join(format!("{prefix}-{}.png", index + 1));
        fs::copy(&from, &to)
            .map_err(|error| fsx::node_message_two(&error, "copyfile", &from, &to))?;
    }
    Ok(())
}

const TEMPLATE_NAMES: [&str; 3] = ["playable.gif", "playable-1.mp4", "playable-2.mp4"];

/// The files `create_playable_fixtures` wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playable {
    pub gif: PathBuf,
    pub videos: [PathBuf; 2],
}

fn ffmpeg_program() -> String {
    std::env::var("FFMPEG_PATH").unwrap_or_else(|_| "ffmpeg".to_owned())
}

/// Runs ffmpeg with `args` and fails with its output when it does not exit 0.
pub fn run_ffmpeg(args: &[&str]) -> Result<(), String> {
    let program = ffmpeg_program();
    let output = Command::new(&program)
        .args(args)
        .output()
        .map_err(|error| format!("cannot run {program}: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "Command failed: {program} {}\n{}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr)
    ))
}

/// Encodes `<prefix>.gif` (one second of `testsrc`) and `<prefix>-1.mp4`, `<prefix>-2.mp4`
/// (eight seconds of `testsrc2`, the second with the index first) into `root`.
pub fn encode_playable_fixtures(root: &Path, prefix: &str) -> Result<Playable, String> {
    let gif = root.join(format!("{prefix}.gif"));
    let videos = [1, 2].map(|index| root.join(format!("{prefix}-{index}.mp4")));
    std::thread::scope(|scope| {
        let gif_path = &gif;
        let gif_job = scope.spawn(move || {
            run_ffmpeg(&[
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=96x64:rate=8",
                "-t",
                "1",
                "-y",
                &gif_path.to_string_lossy(),
            ])
        });
        let video_jobs: Vec<_> = videos
            .iter()
            .enumerate()
            .map(|(index, video)| {
                scope.spawn(move || {
                    let video = video.to_string_lossy();
                    let mut args = vec![
                        "-hide_banner",
                        "-loglevel",
                        "error",
                        "-f",
                        "lavfi",
                        "-i",
                        "testsrc2=size=160x90:rate=24",
                        "-t",
                        "8",
                        "-c:v",
                        "mpeg4",
                        "-q:v",
                        "5",
                        "-an",
                    ];
                    if index == 1 {
                        args.extend(["-movflags", "+faststart"]);
                    }
                    args.extend(["-y", &video]);
                    run_ffmpeg(&args)
                })
            })
            .collect();
        gif_job
            .join()
            .map_err(|_| "gif fixture encoder thread panicked".to_owned())??;
        for job in video_jobs {
            job.join()
                .map_err(|_| "video fixture encoder thread panicked".to_owned())??;
        }
        Ok::<(), String>(())
    })?;
    Ok(Playable { gif, videos })
}

type Built = Arc<Mutex<bool>>;

/// The templates this process has encoded (or is encoding), by absolute path.
fn builds() -> &'static Mutex<HashMap<PathBuf, Built>> {
    static BUILDS: OnceLock<Mutex<HashMap<PathBuf, Built>>> = OnceLock::new();
    BUILDS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Copies a file and refuses to replace one (`COPYFILE_EXCL`).
pub fn copy_new(from: &Path, to: &Path) -> Result<(), String> {
    let wrap = |error: io::Error| fsx::node_message_two(&error, "copyfile", from, to);
    let mut source = fs::File::open(from).map_err(wrap)?;
    let mode = source.metadata().map_err(wrap)?;
    let mut target = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)
        .map_err(wrap)?;
    io::copy(&mut source, &mut target).map_err(wrap)?;
    target.set_permissions(mode.permissions()).map_err(wrap)?;
    Ok(())
}

/// The playable fixtures of `root` as `<prefix>.gif`, `<prefix>-1.mp4` and `<prefix>-2.mp4`.
///
/// With `template` (a directory the caller owns, such as one inside a session's scratch root)
/// the three encodes run once per process for that directory and every call copies the files
/// from it. They are copies, never links: a spec may corrupt its own copy.
pub fn create_playable_fixtures(
    root: &Path,
    prefix: &str,
    template: Option<&Path>,
) -> Result<Playable, String> {
    let Some(template) = template else {
        return encode_playable_fixtures(root, prefix);
    };
    let key = std::path::absolute(template)
        .map_err(|error| fsx::node_message(&error, "realpath", template))?;
    let build = builds()
        .lock()
        .map_err(|_| "the template registry is poisoned".to_owned())?
        .entry(key.clone())
        .or_default()
        .clone();
    {
        let mut built = build
            .lock()
            .map_err(|_| "a template build panicked".to_owned())?;
        if !*built {
            fs::create_dir_all(&key).map_err(|error| fsx::node_message(&error, "mkdir", &key))?;
            encode_playable_fixtures(&key, "playable")?;
            *built = true;
        }
    }
    let gif = root.join(format!("{prefix}.gif"));
    let videos = [1, 2].map(|index| root.join(format!("{prefix}-{index}.mp4")));
    let targets = [&gif, &videos[0], &videos[1]];
    for (name, target) in TEMPLATE_NAMES.iter().zip(targets) {
        copy_new(&key.join(name), target)?;
    }
    Ok(Playable { gif, videos })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    fn repository() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn ffprobe_codec_types(video: &Path) -> Vec<String> {
        let program = std::env::var("FFPROBE_PATH").unwrap_or_else(|_| "ffprobe".to_owned());
        let output = Command::new(program)
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_type",
                "-of",
                "json",
            ])
            .arg(video)
            .output()
            .expect("run ffprobe (the fixtures need ffmpeg and ffprobe)");
        assert!(
            output.status.success(),
            "ffprobe failed on {}",
            video.display()
        );
        let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("ffprobe JSON");
        json["streams"]
            .as_array()
            .expect("streams")
            .iter()
            .map(|stream| {
                stream["codec_type"]
                    .as_str()
                    .expect("codec_type")
                    .to_owned()
            })
            .collect()
    }

    // Needs ffmpeg and ffprobe, as the Node test did.
    #[test]
    fn shared_fixtures_create_real_media_exclusively_in_the_supplied_root() {
        let root = tempfile::tempdir().expect("temporary directory");
        copy_png_fixtures(&icons_directory(&repository()), root.path(), "sample", 4)
            .expect("copy the PNGs");
        let playable =
            create_playable_fixtures(root.path(), "playable", None).expect("encode the media");
        assert_eq!(fs::read_dir(root.path()).expect("read the root").count(), 7);
        let png = fs::read(root.path().join("sample-1.png")).expect("read the PNG");
        assert_eq!(&png[1..4], b"PNG");
        let gif = fs::read(&playable.gif).expect("read the GIF");
        assert_eq!(&gif[..3], b"GIF");
        for video in &playable.videos {
            let mp4 = fs::read(video).expect("read the MP4");
            assert_eq!(&mp4[4..8], b"ftyp");
            let types = ffprobe_codec_types(video);
            assert!(
                types.iter().any(|kind| kind == "video"),
                "{}",
                video.display()
            );
            assert!(
                !types.iter().any(|kind| kind == "audio"),
                "{}",
                video.display()
            );
        }
    }

    #[test]
    fn the_pngs_are_the_icons_in_byte_order_taken_round_again() {
        let root = tempfile::tempdir().expect("temporary directory");
        let icons = icons_directory(&repository());
        copy_png_fixtures(&icons, root.path(), "control", 4).expect("copy the PNGs");
        // 128x128, 16x16, 256x256, 32x32: the order of the names, not of the sizes.
        for (index, icon) in ["128x128", "16x16", "256x256", "32x32"].iter().enumerate() {
            assert_eq!(
                fs::read(root.path().join(format!("control-{}.png", index + 1))).expect("read"),
                fs::read(icons.join(format!("{icon}.png"))).expect("read the icon"),
                "{icon}"
            );
        }
        let empty = tempfile::tempdir().expect("temporary directory");
        assert_eq!(
            copy_png_fixtures(empty.path(), root.path(), "x", 1),
            Err("Cannot seed media: no PNG source files found.".to_owned())
        );
    }

    // Needs ffmpeg.
    #[test]
    fn a_template_is_encoded_once_per_directory_and_every_call_gets_independent_copies() {
        let base = tempfile::tempdir().expect("temporary directory");
        let template = base.path().join("template");
        let first = base.path().join("first");
        let second = base.path().join("second");
        fs::create_dir(&first).expect("create first");
        fs::create_dir(&second).expect("create second");

        create_playable_fixtures(&first, "a", Some(&template)).expect("first call");
        let built = fs::metadata(template.join("playable.gif"))
            .expect("the template")
            .ino();
        let stamp = fs::metadata(template.join("playable-1.mp4"))
            .expect("the template")
            .modified()
            .expect("mtime");
        create_playable_fixtures(&second, "b", Some(&template)).expect("second call");
        assert_eq!(
            fs::metadata(template.join("playable.gif"))
                .expect("metadata")
                .ino(),
            built
        );
        assert_eq!(
            fs::metadata(template.join("playable-1.mp4"))
                .expect("metadata")
                .modified()
                .expect("mtime"),
            stamp
        );
        let names = |directory: &Path| {
            let mut names = fsx::read_names(directory).expect("read names");
            names.sort();
            names
        };
        assert_eq!(
            names(&template),
            ["playable-1.mp4", "playable-2.mp4", "playable.gif"]
        );
        assert_eq!(names(&second), ["b-1.mp4", "b-2.mp4", "b.gif"]);

        let pristine = fs::read(template.join("playable-1.mp4")).expect("read the template");
        assert_eq!(
            fs::read(first.join("a-1.mp4")).expect("read the copy"),
            pristine
        );
        assert_ne!(
            fs::metadata(first.join("a-1.mp4")).expect("metadata").ino(),
            fs::metadata(template.join("playable-1.mp4"))
                .expect("metadata")
                .ino()
        );
        fs::write(first.join("a-1.mp4"), "corrupt").expect("corrupt the copy");
        assert_eq!(
            fs::read(template.join("playable-1.mp4")).expect("read"),
            pristine
        );
        assert_eq!(fs::read(second.join("b-1.mp4")).expect("read"), pristine);

        // A copy never replaces a file.
        let error = create_playable_fixtures(&first, "a", Some(&template)).expect_err("EEXIST");
        assert!(
            error.starts_with("EEXIST: file already exists, copyfile"),
            "{error}"
        );
    }
}
