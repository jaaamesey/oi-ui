import { memo, useEffect, useMemo, useReducer, useState } from "react";
import { createRoot } from "react-dom/client";
import { admits, load, name, route, save, shows } from "./shared.js";

function reduce(todos, a) {
  switch (a.type) {
    case "add": return [...todos, { id: todos.reduce((m, t) => Math.max(m, t.id + 1), 0), title: a.title, done: false }];
    case "edit": return todos.map((t) => (t.id === a.id ? { ...t, ...a.with } : t));
    case "remove": return todos.filter((t) => t.id !== a.id);
    case "all": return todos.map((t) => (t.done === a.done ? t : { ...t, done: a.done }));
    case "clear": return todos.filter((t) => !t.done);
  }
}

const Row = memo(function Row({ t, send }) {
  const [draft, setDraft] = useState(null);
  const commit = () => {
    if (draft === null) return;
    setDraft(null);
    draft.trim() ? send({ type: "edit", id: t.id, with: { title: draft.trim() } }) : send({ type: "remove", id: t.id });
  };
  return (
    <li className={(t.done ? "completed " : "") + (draft !== null ? "editing" : "")}>
      <div className="view">
        <input className="toggle" type="checkbox" aria-label={t.title} checked={t.done} onChange={() => send({ type: "edit", id: t.id, with: { done: !t.done } })} />
        <label onDoubleClick={() => setDraft(t.title)}>{t.title}</label>
        <button className="destroy" aria-label={"Delete " + t.title} onClick={() => send({ type: "remove", id: t.id })} />
      </div>
      {draft !== null && <input className="edit" autoFocus value={draft} onChange={(e) => setDraft(e.target.value)} onBlur={commit}
        onKeyDown={(e) => { if (e.key === "Enter") commit(); if (e.key === "Escape") setDraft(null) }} />}
    </li>
  );
});

function NewTodo({ send }) {
  const [draft, setDraft] = useState("");
  return <input className="new-todo" autoFocus placeholder="What needs to be done?" value={draft} onChange={(e) => setDraft(e.target.value)}
    onKeyDown={(e) => { if (e.key === "Enter" && draft.trim()) { send({ type: "add", title: draft.trim() }); setDraft("") } }} />;
}

function App() {
  const [todos, send] = useReducer(reduce, null, load);
  const [show, setShow] = useState(route);
  useEffect(() => save(todos), [todos]);
  useEffect(() => { const f = () => setShow(route()); addEventListener("hashchange", f); return () => removeEventListener("hashchange", f) }, []);
  const visible = useMemo(() => todos.filter((t) => admits(show, t)), [todos, show]);
  const left = todos.filter((t) => !t.done).length;
  return (
    <section className="todoapp">
      <header className="header"><h1>todos</h1><NewTodo send={send} /></header>
      {todos.length > 0 && <main className="main">
        <input id="toggle-all" className="toggle-all" type="checkbox" checked={left === 0} onChange={(e) => send({ type: "all", done: e.target.checked })} />
        <label htmlFor="toggle-all">Mark all as complete</label>
        <ul className="todo-list">{visible.map((t) => <Row key={t.id} t={t} send={send} />)}</ul>
      </main>}
      {todos.length > 0 && <footer className="footer">
        <span className="todo-count"><strong>{left}</strong> {left === 1 ? "item" : "items"} left</span>
        <ul className="filters">{shows.map((s) => <li key={s}><a className={s === show ? "selected" : ""} href={"#/" + (s === "all" ? "" : s)}>{name(s)}</a></li>)}</ul>
        {left < todos.length && <button className="clear-completed" onClick={() => send({ type: "clear" })}>Clear completed</button>}
      </footer>}
    </section>
  );
}
createRoot(document.getElementById("app")).render(<App />);
