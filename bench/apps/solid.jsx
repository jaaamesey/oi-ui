import { For, Show, createEffect, createMemo, createSignal, onCleanup } from "solid-js";
import { createStore } from "solid-js/store";
import { render } from "solid-js/web";
import { admits, load, name, route, save, shows } from "./shared.js";

function Row(props) {
  const [draft, setDraft] = createSignal(null);
  const commit = () => {
    const d = draft();
    if (d === null) return;
    setDraft(null);
    d.trim() ? props.edit({ title: d.trim() }) : props.remove();
  };
  return (
    <li classList={{ completed: props.t.done, editing: draft() !== null }}>
      <div class="view">
        <input class="toggle" type="checkbox" aria-label={props.t.title} checked={props.t.done} onChange={(e) => props.edit({ done: e.target.checked })} />
        <label onDblClick={() => setDraft(props.t.title)}>{props.t.title}</label>
        <button class="destroy" aria-label={"Delete " + props.t.title} onClick={props.remove} />
      </div>
      <Show when={draft() !== null}>
        <input class="edit" ref={(e) => setTimeout(() => e.focus())} value={draft()} onInput={(e) => setDraft(e.target.value)} onBlur={commit}
          onKeyDown={(e) => { if (e.key === "Enter") commit(); if (e.key === "Escape") setDraft(null) }} />
      </Show>
    </li>
  );
}

function App() {
  const [todos, set] = createStore(load());
  const [show, setShow] = createSignal(route());
  const onHash = () => setShow(route());
  addEventListener("hashchange", onHash);
  onCleanup(() => removeEventListener("hashchange", onHash));
  createEffect(() => save(todos));
  const visible = createMemo(() => todos.filter((t) => admits(show(), t)));
  const left = createMemo(() => todos.filter((t) => !t.done).length);
  const add = (e) => {
    if (e.key !== "Enter" || !e.target.value.trim()) return;
    set(todos.length, { id: todos.reduce((m, t) => Math.max(m, t.id + 1), 0), title: e.target.value.trim(), done: false });
    e.target.value = "";
  };
  return (
    <section class="todoapp">
      <header class="header"><h1>todos</h1><input class="new-todo" autofocus placeholder="What needs to be done?" onKeyDown={add} /></header>
      <Show when={todos.length > 0}>
        <main class="main">
          <input id="toggle-all" class="toggle-all" type="checkbox" checked={left() === 0} onChange={(e) => set({ from: 0, to: todos.length - 1 }, "done", e.target.checked)} />
          <label for="toggle-all">Mark all as complete</label>
          <ul class="todo-list">
            <For each={visible()}>{(t) => <Row t={t} edit={(w) => set((x) => x.id === t.id, w)} remove={() => set((l) => l.filter((x) => x.id !== t.id))} />}</For>
          </ul>
        </main>
        <footer class="footer">
          <span class="todo-count"><strong>{left()}</strong> {left() === 1 ? "item" : "items"} left</span>
          <ul class="filters"><For each={shows}>{(s) => <li><a classList={{ selected: s === show() }} href={"#/" + (s === "all" ? "" : s)}>{name(s)}</a></li>}</For></ul>
          <Show when={left() < todos.length}><button class="clear-completed" onClick={() => set((l) => l.filter((x) => !x.done))}>Clear completed</button></Show>
        </footer>
      </Show>
    </section>
  );
}
render(App, document.getElementById("app"));
