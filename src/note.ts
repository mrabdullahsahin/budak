import { api, type AppError, asError, type NoteText, type Project, type ProjectField } from "./api";

/** Time without typing before something is saved. */
const PAUSE = 1000;

export interface NoteState {
  /** What is in the field. Null until the file has been read. */
  text: string | null;
  /** What the file says, as far as is known. */
  saved: string;
  /** The next step while it is not saved yet. */
  next: string | null;
  /** The file was changed elsewhere, and so was the text here. */
  conflict: boolean;
  /** Something was saved since it was opened. */
  wrote: boolean;
  error: AppError | null;
}

export const isDirty = (s: NoteState) => (s.text !== null && s.text !== s.saved) || s.next !== null;

/**
 * One file in the notes folder while it is edited. It lives outside of the page, so that leaving the
 * page in the middle of a sentence loses nothing. Everything that reads or writes runs one after
 * the other, because each step needs the version the last one left behind.
 */
export class NoteFile {
  state: NoteState = { text: null, saved: "", next: null, conflict: false, wrote: false, error: null };
  onProject: (project: Project) => void = () => undefined;
  private version = "";
  private timer = 0;
  private queue: Promise<unknown> = Promise.resolve();
  private listeners = new Set<() => void>();
  /** The next step as it was when it was first changed here. */
  private oldNext = "";
  /** Someone else changed the next step too, so it is only saved when the user says so. */
  private held = false;

  constructor(
    private folder: string,
    private id: string,
  ) {}

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => void this.listeners.delete(listener);
  };
  read = () => this.state;

  private set(change: Partial<NoteState>) {
    this.state = { ...this.state, ...change };
    this.keepDraft();
    for (const l of this.listeners) l();
  }

  private run<T>(work: () => Promise<T>): Promise<T> {
    const result = this.queue.then(work);
    this.queue = result.catch(() => undefined);
    return result;
  }

  // If the app is closed, the Rust side saves the draft. What it cannot save waits here for the next start.
  private get key() {
    return `note:${this.folder}:${this.id}`;
  }
  private hasDraft = false;
  private keepDraft() {
    const { text, saved, next } = this.state;
    if (text === null) return;
    const changed = text !== saved ? text : null;
    if (changed === null) localStorage.removeItem(this.key);
    else localStorage.setItem(this.key, JSON.stringify({ version: this.version, text: changed }));
    const dirty = isDirty(this.state);
    if (!dirty && !this.hasDraft) return;
    this.hasDraft = dirty;
    void api.holdNote(this.id, dirty ? { version: this.version, text: changed, next } : null).catch(() => undefined);
  }

  /** Reads the file and takes over what is new, unless that would replace what was typed here. */
  private async look() {
    const file = await api.readNote(this.id);
    const { text, saved, conflict } = this.state;
    if (text === null) return this.start(file);
    if (file.version === this.version) return this.set({ error: null });
    // Only the fields above the text changed, or there is nothing to lose. A conflict stays until it is solved.
    if (file.text === text || (!conflict && (file.text === saved || text === saved))) {
      this.version = file.version;
      this.set({ text: text === saved ? file.text : text, saved: file.text, conflict: false, error: null });
    } else this.set({ conflict: true, error: null });
  }

  private start(file: NoteText) {
    const kept = JSON.parse(localStorage.getItem(this.key) ?? "null") as NoteText | null;
    this.version = kept && kept.text !== file.text ? kept.version : file.version;
    const conflict = this.version !== file.version;
    this.set({ text: kept?.text ?? file.text, saved: file.text, conflict, error: null });
    if (isDirty(this.state) && !conflict) this.later();
  }

  check = () => this.run(() => this.look()).catch((e: unknown) => this.set({ error: asError(e) }));

  private later() {
    clearTimeout(this.timer);
    this.timer = window.setTimeout(() => void this.save(), PAUSE);
  }

  type(text: string) {
    this.set({ text });
    this.later();
  }

  typeNext(next: string, old: string) {
    if (this.state.next === null) this.oldNext = old;
    this.held = false;
    this.set({ next: next === this.oldNext ? null : next });
    this.later();
  }

  save = () => {
    clearTimeout(this.timer);
    return this.run(async () => {
      try {
        await this.saveNext();
        await this.saveText();
      } catch (e) {
        this.set({ error: asError(e) });
      }
    });
  };

  retry = () => {
    this.held = false;
    return this.state.text === null ? this.check() : this.save();
  };

  private async saveText(again = true): Promise<void> {
    const { text, saved, conflict } = this.state;
    if (text === null || text === saved || conflict) return;
    try {
      this.version = await api.saveNote(this.id, this.version, text);
      this.set({ saved: text, wrote: true, error: null });
    } catch (e) {
      if (!again || asError(e).kind !== "outdated") throw e;
      await this.look();
      await this.saveText(false);
    }
  }

  private async saveNext(again = true): Promise<void> {
    const { next, conflict } = this.state;
    if (next === null || conflict || this.held) return;
    try {
      const project = await this.write("next", next.trim());
      // More can have been typed in the meantime.
      this.oldNext = project.next;
      this.set({ next: this.state.next === next ? null : this.state.next, wrote: true, error: null });
    } catch (e) {
      const error = asError(e);
      if (error.kind !== "outdated") throw e;
      await this.look();
      const now = (await api.board()).projects.find((p) => p.id === this.id);
      if (again && now?.next === this.oldNext) return this.saveNext(false);
      this.held = true;
      if (now) this.onProject(now);
      throw e;
    }
  }

  private async write(field: ProjectField, value: string) {
    const project = await api.setProjectField({ id: this.id, version: this.version }, field, value);
    this.version = project.version;
    this.onProject(project);
    return project;
  }

  /** What was typed before is saved first. */
  setField(field: ProjectField, value: string) {
    void this.save();
    return this.run(() => this.write(field, value)).then(
      () => this.set({ wrote: true, error: null }),
      async (e: unknown) => {
        await this.check();
        this.set({ error: asError(e) });
      },
    );
  }

  /** Ends a conflict: with the file as it is now, or with the text from here in it. */
  solve(mine: boolean) {
    return this.run(async () => {
      try {
        const file = await api.readNote(this.id);
        this.version = file.version;
        this.set({ text: mine ? this.state.text : file.text, saved: file.text, conflict: false, error: null });
        await this.saveText();
        await this.saveNext();
      } catch (e) {
        this.set({ error: asError(e) });
      }
    });
  }
}

const files = new Map<string, NoteFile>();

export function noteFile(folder: string, id: string): NoteFile {
  const key = `${folder}\n${id}`;
  const file = files.get(key) ?? new NoteFile(folder, id);
  files.set(key, file);
  return file;
}
