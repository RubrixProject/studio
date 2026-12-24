//! Saves a project while somebody goes on editing it.
//!
//! Writing the source of a large project takes a third of a second, because it is one document. So another thread does
//! that. It has a copy of the project, hears of every step, and notes the step at once in a small journal. A while after
//! the last step it writes the whole document. Whatever happens to the program in between, [`Editor::open`] finds the
//! source and the journal, and nothing is lost.
//!
//! It also notices when somebody else saves the project, for example an agent. Then both copies of the project have to
//! learn that at the same moment: the thread says [`News::Changed`], the editor stops for a moment and answers with
//! [`Keeper::catch_up`], and the thread says what is different with [`News::Outside`].
use super::*;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// After a step, others often follow at once.
const QUIET: Duration = Duration::from_millis(400);
/// But it never takes longer than this until everything is in the source file.
const LONGEST: Duration = Duration::from_secs(5);
/// How often somebody looks whether the file is still the same.
const LOOK: Duration = Duration::from_millis(500);

enum Order {
    Step(Step),
    Save,
    CatchUp,
    Build(Id),
    End,
}

#[derive(Debug)]
pub enum News {
    /// So many steps more are in the source file now.
    Saved {
        revision: String,
        steps: usize,
        took: Duration,
    },
    /// Somebody else has saved this project. No step may follow until [`News::Outside`] or [`News::Trouble`] is there.
    Changed,
    /// Give this to [`Editor::take_over`]. `replaced` if the two versions did not fit together.
    Outside {
        change: Arc<Change>,
        history: History,
        revision: String,
        unsaved: usize,
        replaced: bool,
    },
    /// Saving does not work at the moment. The thread tries it again.
    Trouble(String),
    Built(Id, Result<Build>),
}

pub struct Keeper {
    orders: Sender<Order>,
    news: Receiver<News>,
    thread: Option<JoinHandle<Result<()>>>,
}

impl Keeper {
    /// `copy` is the same project once more, in the same state. `tell` is called whenever there are news.
    pub fn new(copy: Editor, tell: impl Fn() + Send + 'static) -> Result<Keeper> {
        let ((orders, given), (say, news)) = (channel(), channel());
        let mut writer = Writer { editor: copy, say, tell: Box::new(tell), due: None, first: None, slow: QUIET };
        let thread = std::thread::Builder::new()
            .name("keeper".into())
            .spawn(move || writer.run(&given))
            .map_err(|e| e.to_string())?;
        Ok(Keeper { orders, news, thread: Some(thread) })
    }
    fn order(&self, order: Order) {
        // If the thread is gone, `finish` says why.
        let _ = self.orders.send(order);
    }
    pub fn step(&self, step: Step) {
        self.order(Order::Step(step));
    }
    /// Do not wait any longer.
    pub fn save(&self) {
        self.order(Order::Save);
    }
    pub fn catch_up(&self) {
        self.order(Order::CatchUp);
    }
    /// Saves the project and builds a level from it. The answer is [`News::Built`].
    pub fn build(&self, scene: Id) {
        self.order(Order::Build(scene));
    }
    pub fn news(&self) -> Option<News> {
        self.news.try_recv().ok()
    }
    /// Waits for news, for tools and tests.
    pub fn wait(&self, longest: Duration) -> Option<News> {
        self.news.recv_timeout(longest).ok()
    }
    /// Saves what is left and ends. An error means that the last steps are only in the journal, or nowhere.
    pub fn finish(mut self) -> Result<()> {
        self.order(Order::End);
        match self.thread.take().map(JoinHandle::join) {
            Some(Ok(result)) => result,
            _ => Err("the part of Studio that saves has stopped".into()),
        }
    }
}

struct Writer {
    editor: Editor,
    say: Sender<News>,
    tell: Box<dyn Fn() + Send>,
    /// When the next save begins.
    due: Option<Instant>,
    /// When the first step came that is not saved.
    first: Option<Instant>,
    /// Pause after a step. Longer for projects that take long.
    slow: Duration,
}

impl Writer {
    fn say(&self, news: News) {
        let _ = self.say.send(news);
        (self.tell)();
    }
    fn run(&mut self, orders: &Receiver<Order>) -> Result<()> {
        // Somebody waits for an answer to `Changed`.
        let mut asked = false;
        let mut trouble = false;
        loop {
            let wait = self.due.map_or(LOOK, |due| due.saturating_duration_since(Instant::now()).min(LOOK));
            match orders.recv_timeout(wait) {
                Ok(Order::Step(step)) => {
                    if let Err(why) = self.editor.follow(&step) {
                        // The two copies are different, and saving this one would lose something.
                        self.say(News::Trouble(format!(
                            "the copy of the project that is saved is not up to date: {why}"
                        )));
                        return Err(why);
                    }
                    if let Err(why) = self.editor.note(&step) {
                        self.say(News::Trouble(why));
                    }
                    let now = Instant::now();
                    let first = *self.first.get_or_insert(now);
                    self.due = Some((now + self.slow).min(first + LONGEST));
                }
                Ok(Order::Save) => self.due = Some(Instant::now()),
                Ok(Order::CatchUp) => {
                    asked = false;
                    match self.editor.catch_up() {
                        Ok((change, replaced)) => {
                            let unsaved = self.editor.unsaved();
                            if unsaved > 0 {
                                self.due = Some(Instant::now());
                            }
                            let revision = self.editor.revision().unwrap_or_default().to_owned();
                            let history = self.editor.history().clone();
                            self.say(News::Outside { change, history, revision, unsaved, replaced });
                        }
                        // For example while a tool is still writing it. The person sees that, and we look again.
                        Err(why) => self.say(News::Trouble(format!("project.json cannot be read: {why}"))),
                    }
                }
                Ok(Order::Build(scene)) => {
                    let built = self.save(&mut asked).and_then(|()| self.editor.build(scene));
                    self.say(News::Built(scene, built));
                }
                Ok(Order::End) | Err(RecvTimeoutError::Disconnected) => {
                    if self.editor.unsaved() == 0 {
                        return Ok(());
                    }
                    return match self.editor.save() {
                        Err(why) if why == CHANGED => {
                            self.editor.catch_up()?;
                            if self.editor.unsaved() > 0 { self.editor.save() } else { Ok(()) }
                        }
                        other => other,
                    };
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            if asked {
                continue;
            }
            if self.due.is_some_and(|due| Instant::now() >= due) {
                match self.save(&mut asked) {
                    Ok(()) => trouble = false,
                    Err(why) => {
                        if !asked && !std::mem::replace(&mut trouble, true) {
                            self.say(News::Trouble(why));
                        }
                        self.due = Some(Instant::now() + LONGEST);
                    }
                }
            } else if self.due.is_none() && !self.editor.is_current() {
                asked = true;
                self.say(News::Changed);
            }
        }
    }
    fn save(&mut self, asked: &mut bool) -> Result<()> {
        let steps = self.editor.unsaved();
        if steps > 0 {
            let began = Instant::now();
            if let Err(why) = self.editor.save() {
                if why == CHANGED && !std::mem::replace(asked, true) {
                    self.say(News::Changed);
                }
                return Err(why);
            }
            let took = began.elapsed();
            // The disk shall rest longer than it works.
            self.slow = QUIET.max(took * 3).min(LONGEST);
            let revision = self.editor.revision().unwrap_or_default().to_owned();
            self.say(News::Saved { revision, steps, took });
        }
        (self.due, self.first) = (None, None);
        Ok(())
    }
}
