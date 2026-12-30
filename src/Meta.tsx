import { useState } from "react";
import { api, type AppError, asError, type Choices, type Edit, type Edited, type Link } from "./api";
import { useText } from "./i18n";
import { ErrorNote, Icon, Labels } from "./ui";

type Field = "labels" | "assignees" | "milestone";
const FIELDS: Field[] = ["labels", "assignees", "milestone"];

interface Props {
  link: Link;
  number: number;
  pull: boolean;
  value: Edited;
  onChange: (value: Edited) => void;
}

/** Labels, people and milestone of an issue or request, each with a way to change it. */
export function Meta({ link, number, pull, value, onChange }: Props) {
  const { t } = useText();
  const [editing, setEditing] = useState<Field | null>(null);
  const [choices, setChoices] = useState<Choices | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<AppError | null>(null);

  const start = async (field: Field) => {
    setEditing(field);
    setError(null);
    if (choices) return;
    try {
      setChoices(await api.choices(link));
    } catch (e) {
      setError(asError(e));
      setEditing(null);
    }
  };

  const save = async (edit: Edit) => {
    setSaving(true);
    setError(null);
    try {
      onChange(await api.edit(link, number, pull, edit));
      setEditing(null);
    } catch (e) {
      setError(asError(e));
    }
    setSaving(false);
  };

  const shown: Record<Field, React.ReactNode> = {
    labels: value.labels.length > 0 && <Labels labels={value.labels} />,
    assignees: value.assignees.map((p) => p.login).join(", "),
    milestone: value.milestone?.title,
  };

  return (
    <div className="meta">
      <dl>
        {FIELDS.map((field) => (
          <div key={field}>
            <dt>{t(field)}</dt>
            <dd>
              {shown[field] || <span className="quiet">{t("none")}</span>}
              <button
                type="button"
                className="plain-icon"
                aria-expanded={editing === field}
                aria-label={t("change", { what: t(field) })}
                title={t("change", { what: t(field) })}
                onClick={() => (editing === field ? setEditing(null) : void start(field))}
              >
                <Icon name="edit" />
              </button>
            </dd>
          </div>
        ))}
      </dl>
      {error && <ErrorNote error={error} />}
      {editing && !choices && <p className="quiet">{t("loading")}</p>}
      {editing && choices && (
        <Picker
          key={editing}
          title={t(editing)}
          single={editing === "milestone"}
          options={options(editing, choices, value)}
          picked={picked(editing, value)}
          saving={saving}
          onCancel={() => setEditing(null)}
          onSave={(ids) => void save(toEdit(editing, ids, choices, value))}
        />
      )}
    </div>
  );
}

interface Option {
  id: string;
  name: string;
  color?: string;
}

function options(field: Field, choices: Choices, value: Edited): Option[] {
  // What is set now can be missing from the choices, for example a closed milestone.
  const known: Option[] =
    field === "labels"
      ? [...choices.labels, ...value.labels].map((l) => ({ id: l.name, name: l.name, color: l.color }))
      : field === "assignees"
        ? [...choices.people, ...value.assignees].map((p) => ({ id: p.login, name: p.login }))
        : [...choices.milestones, ...(value.milestone ? [value.milestone] : [])].map((m) => ({ id: String(m.id), name: m.title }));
  return known.filter((o, i) => known.findIndex((x) => x.id === o.id) === i);
}

function picked(field: Field, value: Edited): string[] {
  if (field === "labels") return value.labels.map((l) => l.name);
  if (field === "assignees") return value.assignees.map((p) => p.login);
  return value.milestone ? [String(value.milestone.id)] : [];
}

function toEdit(field: Field, ids: string[], choices: Choices, value: Edited): Edit {
  if (field === "milestone") return { milestone: Number(ids[0] ?? 0) };
  const before = picked(field, value);
  const add = ids.filter((id) => !before.includes(id));
  const remove = before.filter((id) => !ids.includes(id));
  if (field === "labels") return { labels: { add, remove } };
  const people = [...choices.people, ...value.assignees];
  const find = (id: string) => people.find((p) => p.login === id)!;
  return { assignees: { add: add.map(find), remove: remove.map(find) } };
}

interface PickerProps {
  title: string;
  /** At most one can be chosen. */
  single: boolean;
  options: Option[];
  picked: string[];
  saving: boolean;
  onSave: (ids: string[]) => void;
  onCancel: () => void;
}

const MAX_OPTIONS = 200;

function Picker({ title, single, options, picked, saving, onSave, onCancel }: PickerProps) {
  const { t } = useText();
  const [ids, setIds] = useState(picked);
  const [filter, setFilter] = useState("");
  const words = filter.toLocaleLowerCase().split(/\s+/).filter(Boolean);
  const visible = options.filter((o) => words.every((w) => o.name.toLocaleLowerCase().includes(w))).slice(0, MAX_OPTIONS);
  return (
    <form
      className="picker"
      aria-label={title}
      onKeyDown={(e) => e.key === "Escape" && onCancel()}
      onSubmit={(e) => {
        e.preventDefault();
        if (!saving) onSave(ids);
      }}
    >
      <input
        type="search"
        autoFocus
        value={filter}
        placeholder={t("find")}
        aria-label={t("find")}
        onChange={(e) => setFilter(e.target.value)}
      />
      <ul>
        {visible.map((o) => (
          <li key={o.id}>
            <label className="check">
              <input
                type="checkbox"
                checked={ids.includes(o.id)}
                onChange={(e) => {
                  const others = single ? [] : ids.filter((id) => id !== o.id);
                  setIds(e.target.checked ? [...others, o.id] : others);
                }}
              />
              {o.color ? <Labels labels={[{ name: o.name, color: o.color }]} /> : o.name}
            </label>
          </li>
        ))}
        {!visible.length && <li className="quiet">{t("nothingFound")}</li>}
      </ul>
      <div className="actions">
        <button type="button" onClick={onCancel}>
          {t("cancel")}
        </button>
        <button className="primary" disabled={saving}>
          {t("save")}
        </button>
      </div>
    </form>
  );
}
