//! The network on the graphics card, in a process of its own.
//!
//! Graphics drivers crash or hang in ways that no program can catch. Here only this helper goes
//! down with them, and the song goes on on the processor.

use crate::{
    spectra::{INPUT, OUTPUT},
    Error,
};
use std::{
    io::{self, Read, Write},
    slice,
    sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender},
    thread,
    time::Duration,
};

/// Comes before every answer.
const DONE: u8 = 1;
const FAILED: u8 = 0;
/// Longest reason that is read, in bytes.
const REASON: u32 = 4096;

fn bytes(numbers: &[f32]) -> &[u8] {
    unsafe { slice::from_raw_parts(numbers.as_ptr().cast(), size_of_val(numbers)) }
}

fn bytes_mut(numbers: &mut [f32]) -> &mut [u8] {
    let length = size_of_val(numbers);
    // Any bytes make up a number.
    unsafe { slice::from_raw_parts_mut(numbers.as_mut_ptr().cast(), length) }
}

/// How much goes through a pipe at once. Windows may refuse to send 60 MB in one go when memory is
/// scarce.
const PIECE: usize = 1 << 18;

fn send(to: &mut impl Write, numbers: &[f32]) -> io::Result<()> {
    for piece in bytes(numbers).chunks(PIECE) {
        to.write_all(piece)?;
    }
    to.flush()
}

fn receive(from: &mut impl Read, numbers: &mut [f32]) -> io::Result<()> {
    let mut pieces = bytes_mut(numbers).chunks_mut(PIECE);
    pieces.try_for_each(|piece| from.read_exact(piece))
}

fn gone(error: io::Error) -> Error {
    Error::Network(format!("the helper is gone: {error}"))
}

// In the helper

fn refuse(to: &mut impl Write, error: &Error) -> io::Result<()> {
    let reason = error.to_string();
    to.write_all(&[FAILED])?;
    to.write_all(&(reason.len() as u32).to_le_bytes())?;
    to.write_all(reason.as_bytes())?;
    to.flush()
}

/// Says that it is ready, and then runs the network as often as it is asked to.
fn serve(
    mut from: impl Read,
    mut to: impl Write,
    mut run: impl FnMut(&mut [f32], &mut [f32]) -> Result<(), Error>,
) -> io::Result<()> {
    to.write_all(&[DONE])?;
    to.flush()?;
    let mut input = vec![0.0; INPUT];
    let mut output = vec![0.0; OUTPUT];
    // An error means that nobody is there any more.
    while receive(&mut from, &mut input).is_ok() {
        match run(&mut input, &mut output) {
            Ok(()) => {
                to.write_all(&[DONE])?;
                send(&mut to, &output)?;
            }
            Err(error) => refuse(&mut to, &error)?,
        }
    }
    Ok(())
}

// In Yapdeck

fn answer(from: &mut impl Read, mut output: Vec<f32>) -> Result<Vec<f32>, Error> {
    let mut state = [FAILED];
    from.read_exact(&mut state).map_err(gone)?;
    if state[0] == DONE {
        receive(from, &mut output).map_err(gone)?;
        return Ok(output);
    }
    let mut length = [0; 4];
    from.read_exact(&mut length).map_err(gone)?;
    let mut reason = vec![0; u32::from_le_bytes(length).min(REASON) as usize];
    from.read_exact(&mut reason).map_err(gone)?;
    Err(Error::Network(
        String::from_utf8_lossy(&reason).into_owned(),
    ))
}

/// A conversation with a helper. A thread leads it, as nobody can wait for a pipe with a limit.
struct Talk {
    questions: Sender<Vec<f32>>,
    answers: Receiver<Result<Vec<f32>, Error>>,
}

impl Talk {
    fn new(mut to: impl Write + Send + 'static, mut from: impl Read + Send + 'static) -> Self {
        let (questions, asked) = channel::<Vec<f32>>();
        let (tell, answers) = channel();
        thread::spawn(move || {
            // The first answer comes without a question, once it is ready.
            let mut last = answer(&mut from, Vec::new());
            loop {
                let is_over = last.is_err();
                if tell.send(last).is_err() || is_over {
                    return;
                }
                let Ok(input) = asked.recv() else {
                    return;
                };
                let sent = send(&mut to, &input);
                last = sent
                    .map_err(gone)
                    .and_then(|()| answer(&mut from, vec![0.0; OUTPUT]));
            }
        });
        Self { questions, answers }
    }

    fn wait(&self, limit: Duration) -> Result<Vec<f32>, Error> {
        match self.answers.recv_timeout(limit) {
            Ok(answer) => answer,
            Err(RecvTimeoutError::Timeout) => {
                Err(Error::Network(format!("no answer after {limit:?}")))
            }
            Err(RecvTimeoutError::Disconnected) => Err(Error::Network("the helper is gone".into())),
        }
    }

    fn ask(&self, input: &[f32], limit: Duration) -> Result<Vec<f32>, Error> {
        // If it is gone, waiting tells.
        let _ = self.questions.send(input.to_vec());
        self.wait(limit)
    }
}

#[cfg(windows)]
pub use process::{help, Helper};

#[cfg(windows)]
mod process {
    use super::{refuse, serve, Talk};
    use crate::{onnx::Session, Error};
    use std::{
        env, io,
        os::windows::process::CommandExt,
        path::Path,
        process::{Child, Command, Stdio},
        time::Duration,
    };
    use windows_sys::Win32::System::{
        Diagnostics::Debug::{SetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX},
        Threading::{
            GetCurrentThread, SetThreadPriority, CREATE_NO_WINDOW, THREAD_PRIORITY_BELOW_NORMAL,
        },
    };

    const FLAG: &str = "--split-songs";
    /// The library has to load, and the driver to prepare every step, which it does in the first run.
    /// Next to a game that takes 20 seconds even on a fast card.
    const FIRST: Duration = Duration::from_secs(90);
    /// For a piece of 8 seconds. The processor would have been done long ago.
    const USUAL: Duration = Duration::from_secs(20);

    /// Call this first in `main` with all arguments. True if this process was only there to help,
    /// and is done.
    pub fn help(arguments: &[String]) -> bool {
        let [_, flag, folder] = arguments else {
            return false;
        };
        if flag != FLAG {
            return false;
        }
        unsafe {
            // Nobody needs to see it if the driver takes this down.
            SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
            // Only the threads give way to others. A graphics card that is busy with a game would
            // hardly ever get to a whole process that does.
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
        let mut to = io::stdout().lock();
        // Either way, whoever asked finds out by themselves.
        let _ = match Session::on_gpu(Path::new(folder)) {
            Ok(mut session) => serve(io::stdin().lock(), &mut to, |input, output| {
                session.run(input, output)
            }),
            Err(error) => refuse(&mut to, &error),
        };
        true
    }

    pub struct Helper {
        talk: Talk,
        process: Child,
        has_run: bool,
    }

    impl Helper {
        pub fn open(folder: &Path) -> Result<Self, Error> {
            let failed = |error: io::Error| Error::Network(error.to_string());
            let mut process = Command::new(env::current_exe().map_err(failed)?)
                .arg(FLAG)
                .arg(folder)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(failed)?;
            let (Some(to), Some(from)) = (process.stdin.take(), process.stdout.take()) else {
                return Err(Error::Network("the helper has no pipes".into()));
            };
            let helper = Self {
                talk: Talk::new(to, from),
                process,
                has_run: false,
            };
            helper.talk.wait(FIRST)?;
            Ok(helper)
        }

        pub fn run(&mut self, input: &[f32], output: &mut [f32]) -> Result<(), Error> {
            let limit = if self.has_run { USUAL } else { FIRST };
            output.copy_from_slice(&self.talk.ask(input, limit)?);
            self.has_run = true;
            Ok(())
        }
    }

    impl Drop for Helper {
        fn drop(&mut self) {
            // Without waiting for it, as a driver that hangs may hold on to it.
            let _ = self.process.kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOON: Duration = Duration::from_secs(20);

    /// A helper that has said all this already.
    fn talk(said: Vec<u8>) -> Talk {
        Talk::new(io::sink(), io::Cursor::new(said))
    }

    #[test]
    fn numbers_arrive_as_they_were_sent() {
        let mut input = vec![0.25; INPUT];
        input[INPUT - 1] = -3.5;
        let mut said = Vec::new();
        serve(bytes(&input), &mut said, |input, output| {
            output.fill(input[0]);
            output[OUTPUT - 1] = input[INPUT - 1];
            Ok(())
        })
        .unwrap();
        let talk = talk(said);
        assert!(talk.wait(SOON).unwrap().is_empty());
        let output = talk.ask(&input, SOON).unwrap();
        assert_eq!((output.len(), output[0]), (OUTPUT, 0.25));
        assert_eq!(output[OUTPUT - 1], -3.5);
        // It has nothing more to say, like one that crashed.
        assert!(talk.ask(&input, SOON).is_err());
        assert!(talk.ask(&input, SOON).is_err());
    }

    #[test]
    fn reasons_arrive_as_well() {
        let mut said = Vec::new();
        refuse(&mut said, &Error::Network("no such card".into())).unwrap();
        let error = talk(said).wait(SOON).unwrap_err();
        assert_eq!(error.to_string(), "no such card");
    }
}
