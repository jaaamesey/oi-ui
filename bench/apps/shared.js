// Saved exactly like the oi-ui example, so every app starts from the same bytes.
export const load = () => (localStorage.getItem("todos") ?? "").split("\n").filter(Boolean).map((l, id) => ({ id, title: l.slice(1), done: l[0] === "x" }));
export const save = (todos) => localStorage.setItem("todos", todos.map((t) => (t.done ? "x" : "-") + t.title).join("\n"));
export const route = () => location.hash.slice(2) || "all";
export const admits = (show, t) => show === "all" || (show === "completed") === t.done;
export const shows = ["all", "active", "completed"];
export const name = (s) => s[0].toUpperCase() + s.slice(1);
