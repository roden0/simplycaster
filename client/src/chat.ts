// Room Chat (ADR-0015): text to the whole Room or to one Participant, relayed by the Coordinator
// over the Room's WebSocket and kept only in its memory. Notices are visual only: no sound.

import { t } from "./i18n.ts";
import { el } from "./dom.ts";
import type { ClientMessage } from "./protocol/ClientMessage.ts";
import type { ServerMessage } from "./protocol/ServerMessage.ts";

type ChatMessage = Extract<ServerMessage, { type: "chat" }>;

/** Same as the Coordinator's MAX_CHAT_CHARS. */
const MAX_CHAT_CHARS = 500;

export function createChat(opts: {
  send: (msg: ClientMessage) => void;
  me: () => string;
  /** Coordinator clock minus local clock, to show each message's local time. */
  clockOffsetMs: () => number;
}) {
  const log = el("ol");
  log.className = "chat-log";
  log.setAttribute("role", "log");
  log.setAttribute("aria-label", t("chat"));
  const empty = el("p", t("chatEmpty"));
  empty.className = "meta";

  const to = el("select");
  const toLabel = el("label", t("chatTo"));
  toLabel.className = "field";
  toLabel.append(to);
  const text = el("input");
  text.maxLength = MAX_CHAT_CHARS;
  text.setAttribute("aria-label", t("chatMessage"));
  text.placeholder = t("chatMessage");
  const sendButton = el("button", t("chatSend"));
  const form = el("form");
  form.className = "chat-form";
  const line = el("div");
  line.className = "actions";
  line.append(text, sendButton);
  form.append(toLabel, line);
  form.onsubmit = (e) => {
    e.preventDefault();
    const body = text.value.trim();
    if (!body) return;
    opts.send({ type: "chat", to: to.value || null, text: body });
    text.value = "";
  };

  const card = el("aside");
  card.className = "card chat";
  card.append(el("h2", t("chat")), empty, log, form);
  // A private message lights the border until the Participant turns to the Chat.
  const seen = () => card.classList.remove("ping");
  card.addEventListener("focusin", seen);
  card.addEventListener("pointerdown", seen);

  // Unread: arrived while the Chat was out of sight (another tab, or scrolled away on a phone).
  const unreadBar = el("button");
  unreadBar.type = "button";
  unreadBar.className = "chat-unread";
  unreadBar.hidden = true;
  unreadBar.onclick = () => {
    card.scrollIntoView({ behavior: "smooth", block: "end" });
    text.focus({ preventScroll: true });
  };
  /** Each Participant's colour: their place in the roster, the same order in every browser. */
  let order: string[] = [];
  const paint = (item: HTMLElement) => {
    const i = order.indexOf(item.dataset.from!);
    if (i >= 0) item.dataset.color = String(i);
  };
  const title = document.title;
  let unread: ChatMessage[] = [];
  let inView = false;
  const showUnread = () => {
    if (inView && !document.hidden) unread = [];
    document.title = unread.length ? `(${unread.length}) ${title}` : title;
    const last = unread.at(-1);
    unreadBar.hidden = !last || inView;
    if (last) {
      const more = unread.length > 1 ? ` ${t("chatUnreadMore", { count: unread.length - 1 })}` : "";
      unreadBar.textContent = t("chatUnread", { from: last.from, text: last.text }) + more;
    }
  };
  new IntersectionObserver(([entry]) => {
    inView = entry.isIntersecting;
    showUnread();
  }).observe(log);
  document.addEventListener("visibilitychange", showUnread);

  function render(msg: ChatMessage): HTMLElement {
    const mine = msg.from === opts.me();
    const item = el("li");
    item.className = `msg${mine ? " mine" : ""}${msg.to ? " private" : ""}`;
    item.dataset.from = msg.from;
    paint(item); // the history arrives before the roster: painted again then
    const when = new Date(msg.time - opts.clockOffsetMs()).toLocaleTimeString([], {
      hour: "2-digit",
      minute: "2-digit",
    });
    const who = mine
      ? msg.to
        ? t("chatPrivateTo", { name: msg.to })
        : ""
      : msg.to
        ? t("chatPrivateFrom", { name: msg.from })
        : msg.from;
    const meta = el("span", who ? `${who} · ${when}` : when);
    meta.className = "meta";
    const body = el("p", msg.text); // text, never HTML
    item.append(meta, body);
    return item;
  }

  return {
    element: card,
    unreadBar,

    /** `catchingUp`: the history sent on connecting, already seen or not, never a new notice. */
    receive(msg: ChatMessage, catchingUp: boolean) {
      empty.remove();
      const stick = log.scrollTop + log.clientHeight >= log.scrollHeight - 8;
      log.append(render(msg));
      if (stick || msg.from === opts.me()) log.scrollTop = log.scrollHeight;
      if (catchingUp || msg.from === opts.me()) return;
      if (msg.to === opts.me()) card.classList.add("ping");
      unread.push(msg);
      showUnread();
    },

    /** A new connection: the Coordinator sends the history again, so start from nothing. */
    reset() {
      log.replaceChildren();
      card.insertBefore(empty, log);
    },

    /** Who can be written to: everyone, or one of the other Participants. */
    roster(names: string[]) {
      order = names;
      log.querySelectorAll<HTMLElement>(".msg").forEach(paint);
      const current = to.value;
      const everyone = el("option", t("chatEveryone"));
      everyone.value = "";
      to.replaceChildren(
        everyone,
        ...names
          .filter((n) => n !== opts.me())
          .map((n) => {
            const o = el("option", n);
            o.value = n;
            return o;
          }),
      );
      to.value = names.includes(current) ? current : "";
    },

    /** The Room closed: nothing more can be sent. */
    close() {
      for (const c of [to, text, sendButton]) c.disabled = true;
    },
  };
}
