// Runs inside a page of Nexo's own browser (web.rs): lists what is there, clicks, types, scrolls
// and fills in a sign-in. Returns plain data; the page never gets a way to call the app.
(function (cmd) {
  "use strict";
  var say = function (s) { return String(s || "").replace(/\s+/g, " ").trim(); };
  var seen = function (el) {
    if (!el.getClientRects().length) return false;
    var s = getComputedStyle(el);
    return s.visibility !== "hidden" && s.display !== "none" && el.getAttribute("aria-hidden") !== "true";
  };
  var LIST = "a[href],button,input,select,textarea,summary,[contenteditable=''],[contenteditable=true],[role=button],[role=link],[role=tab],[role=menuitem],[role=checkbox],[role=radio],[role=option],[role=switch],[role=combobox],[role=textbox],[role=searchbox]";
  // Web components keep their content in shadow roots.
  var all = function (root, out) {
    root.querySelectorAll("*").forEach(function (el) {
      if (el.matches(LIST)) out.push(el);
      if (el.shadowRoot) all(el.shadowRoot, out);
    });
    return out;
  };
  var label = function (el) {
    var by = (el.getAttribute("aria-labelledby") || "").split(/\s+/).map(function (id) {
      var n = id && document.getElementById(id);
      return n ? n.innerText : "";
    }).join(" ");
    var l = el.labels && el.labels[0] ? el.labels[0].innerText : "";
    var img = el.querySelector && el.querySelector("img[alt],svg[aria-label],svg title");
    var own = /^(INPUT|SELECT|TEXTAREA)$/.test(el.tagName) ? (/^(submit|button|reset)$/.test(el.type) ? el.value : "") : el.innerText;
    return say(el.getAttribute("aria-label") || by || l || own || el.placeholder || el.title ||
      (img && (img.getAttribute("alt") || img.getAttribute("aria-label") || img.textContent)) || el.name || "").slice(0, 100);
  };
  var kind = function (el) {
    var r = el.getAttribute("role");
    if (el.tagName === "A" && !(r === "button")) return /^https?:/i.test(el.href) ? "link" : "button";
    if (el.tagName === "SELECT") return "list";
    if (el.tagName === "TEXTAREA" || el.isContentEditable || r === "textbox" || r === "searchbox") return "field";
    if (el.tagName === "INPUT") {
      if (el.type === "password") return "password";
      if (/^(checkbox|radio)$/.test(el.type)) return el.type;
      return /^(submit|button|reset|image|file)$/.test(el.type) ? "button" : "field";
    }
    return r === "link" ? "link" : r || "button";
  };
  var things = function () {
    return all(document, []).filter(function (el) { return el.type !== "hidden" && !el.disabled && seen(el); });
  };
  var look = function () {
    var near = [], far = [];
    things().forEach(function (el) {
      var r = el.getBoundingClientRect();
      var here = r.bottom > 0 && r.top < innerHeight;
      var it = { el: el, kind: kind(el), label: label(el) };
      if (!it.label && it.kind !== "field" && it.kind !== "password") return;
      if (it.kind === "field" || it.kind === "list") it.value = /^cc-/.test(el.autocomplete || "") ? "" : say(el.tagName === "SELECT" ? (el.selectedOptions[0] || {}).text : el.value).slice(0, 60);
      if (/^(checkbox|radio|switch)$/.test(it.kind)) it.value = el.checked || el.getAttribute("aria-checked") === "true" ? "on" : "off";
      if (it.kind === "list") it.options = Array.prototype.slice.call(el.options, 0, 25).map(function (o) { return say(o.text); });
      (here ? near : far).push(it);
    });
    var items = near.concat(far).slice(0, 120);
    window.__nexoItems = items.map(function (i) { return { el: i.el, label: i.label }; });
    var text = (document.body ? document.body.innerText : "").replace(/[ \t]+/g, " ").replace(/\n\s*\n+/g, "\n").trim();
    var down = document.documentElement.scrollHeight - innerHeight;
    return {
      url: location.href, title: document.title, text: text.slice(cmd.from || 0, (cmd.from || 0) + 8000), length: text.length,
      scrolled: down > 4 ? Math.round(100 * Math.min(1, scrollY / down)) : 100,
      items: items.map(function (i) { return { kind: i.kind, label: i.label, value: i.value || "", options: i.options || [] }; }),
      more: near.length + far.length - items.length,
      said: (window.__nexoSaid || []).splice(0)
    };
  };
  var pick = function () {
    var it = (window.__nexoItems || [])[cmd.n];
    if (!it || !it.el.isConnected || label(it.el) !== cmd.label) throw "The page changed. Read it again first.";
    it.el.scrollIntoView({ block: "center", behavior: "instant" });
    return it.el;
  };
  var press = function (el) {
    var r = el.getBoundingClientRect();
    var at = { bubbles: true, cancelable: true, composed: true, view: window, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 };
    ["pointerdown", "mousedown", "pointerup", "mouseup"].forEach(function (t) {
      el.dispatchEvent(new (/^p/.test(t) && window.PointerEvent ? PointerEvent : MouseEvent)(t, at));
    });
    if (el.focus) el.focus();
    el.click();
  };
  var write = function (el, text) {
    el.focus();
    if (el.isContentEditable) {
      document.getSelection().selectAllChildren(el);
      document.execCommand("insertText", false, text);
      return;
    }
    // Frameworks listen to the browser's own setter.
    var p = el.tagName === "TEXTAREA" ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(p, "value").set.call(el, text);
    el.dispatchEvent(new InputEvent("input", { bubbles: true, data: text, inputType: "insertText" }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  };
  var enter = function (el) {
    var k = { key: "Enter", code: "Enter", keyCode: 13, which: 13, bubbles: true, cancelable: true };
    var go = el.dispatchEvent(new KeyboardEvent("keydown", k));
    el.dispatchEvent(new KeyboardEvent("keyup", k));
    if (go && el.form && el.tagName !== "TEXTAREA") { if (el.form.requestSubmit) el.form.requestSubmit(); else el.form.submit(); }
  };
  try {
    if (/^(click|type|back|signin)$/.test(cmd.do)) { window.__nexoActing = Date.now(); window.__nexoYes = !!cmd.yes; }
    switch (cmd.do) {
      case "state":
        return { ready: document.readyState === "complete", mark: location.href + "|" + (document.body ? document.body.innerText.length : 0) + "|" + document.getElementsByTagName("*").length };
      case "look": return look();
      case "click": press(pick()); return { ok: true };
      case "type": {
        var el = pick(), k = kind(el);
        if (k === "password" || /^(cc-|one-time-code)/.test(el.autocomplete || "")) throw "Passwords, codes and card numbers are not typed here. Use the saved sign-in, or let the user do it.";
        if (el.tagName === "SELECT") {
          var want = say(cmd.text).toLowerCase(), opts = Array.prototype.slice.call(el.options);
          var o = opts.find(function (x) { return say(x.text).toLowerCase() === want; }) || opts.find(function (x) { return say(x.text).toLowerCase().indexOf(want) >= 0; });
          if (!o) throw "That choice is not in the list.";
          el.value = o.value;
          el.dispatchEvent(new Event("input", { bubbles: true }));
          el.dispatchEvent(new Event("change", { bubbles: true }));
          return { ok: true };
        }
        if (k !== "field") throw "That is not a text field.";
        write(el, cmd.text);
        if (cmd.enter) enter(el);
        return { ok: true };
      }
      case "scroll": {
        var by = innerHeight * 0.85 * cmd.pages, y = scrollY;
        window.scrollBy({ top: by, behavior: "instant" });
        if (scrollY === y) {
          // The page itself does not scroll: its largest scrolling part does.
          var boxes = Array.prototype.filter.call(document.querySelectorAll("*"), function (e) {
            return e.scrollHeight > e.clientHeight + 40 && /(auto|scroll)/.test(getComputedStyle(e).overflowY);
          }).sort(function (a, b) { return b.clientHeight * b.clientWidth - a.clientHeight * a.clientWidth; });
          if (boxes[0]) boxes[0].scrollBy({ top: by, behavior: "instant" });
        }
        return { ok: true };
      }
      case "back": history.back(); return { ok: true };
      case "signin": {
        if (location.protocol !== "https:" || location.hostname !== cmd.host) throw "The page changed before signing in.";
        var fields = things().filter(function (e) { return e.tagName === "INPUT"; });
        var pass = fields.filter(function (e) { return e.type === "password"; });
        if (pass.length > 1) throw "This page asks for more than one password, so it does not look like a sign-in.";
        var user = fields.filter(function (e) {
          return /^(text|email|tel|)$/.test(e.type) && !/search|code|otp|captcha/i.test(e.name + e.id + e.autocomplete);
        });
        var name = user.find(function (e) { return /user|email|login|account|phone/i.test(e.autocomplete + e.name + e.id + e.type); }) || user[0];
        if (!pass[0] && !name) throw "There is no sign-in form on this page.";
        if (name && cmd.user) write(name, cmd.user);
        if (pass[0]) write(pass[0], cmd.secret);
        var last = pass[0] || name, form = last.form, scope = form || document;
        var b = scope.querySelector("button[type=submit],input[type=submit]") || things().find(function (e) {
          return kind(e) === "button" && /^(sign in|log ?in|continue|next|anmelden|weiter)$/i.test(label(e));
        });
        if (b && !b.disabled) press(b); else enter(last);
        return { ok: true, done: !!pass[0] };
      }
    }
    throw "Unknown step.";
  } catch (e) {
    return { error: typeof e === "string" ? e : "The page did not allow that (" + say(e && e.message).slice(0, 120) + ")." };
  }
})
