// Mara server admin page (plan 0021 step 4). Builds everything with DOM calls and
// textContent: nothing from the server is ever parsed as HTML.
'use strict';

const main = document.getElementById('main');

/** Make an element: el('button', {class: 'x', onclick: f}, 'text', child…). */
function el(tag, attrs, ...kids) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
    else if (v === true) e.setAttribute(k, '');
    else if (v !== false && v != null) e.setAttribute(k, String(v));
  }
  for (const kid of kids.flat()) {
    if (kid == null) continue;
    e.append(kid instanceof Node ? kid : document.createTextNode(String(kid)));
  }
  return e;
}

async function api(path, body) {
  const opts = body === undefined
    ? { credentials: 'same-origin' }
    : {
        method: 'POST',
        credentials: 'same-origin',
        headers: { 'Content-Type': 'application/json', 'X-Mara-Admin': '1' },
        body: JSON.stringify(body),
      };
  const r = await fetch(path, opts);
  const data = await r.json().catch(() => ({}));
  if (r.status === 401 && path !== '/api/login') {
    show();
    throw new Error('log in again');
  }
  if (!r.ok) throw new Error(data.error || 'HTTP ' + r.status);
  return data;
}

function message(where, text, error) {
  where.textContent = text;
  where.className = 'msg' + (error ? ' err' : '');
}

/** A button that runs `f`, showing its result or error in `out`. */
function action(label, f, out, cls) {
  return el('button', {
    class: cls,
    onclick: async (ev) => {
      ev.target.disabled = true;
      try {
        const done = await f();
        if (done !== false) await show();
      } catch (e) {
        if (out) message(out, e.message, true);
        else alert(e.message);
      } finally {
        ev.target.disabled = false;
      }
    },
  }, label);
}

/** Bytes as GB for an input field: 2147483648 → "2", 1610612736 → "1.5". */
const gib = (b) => (b / 2 ** 30).toFixed(1).replace(/\.0$/, '');

function size(bytes) {
  if (bytes == null) return '—';
  const u = ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  while (bytes >= 1024 && i < u.length - 1) { bytes /= 1024; i++; }
  return (i ? bytes.toFixed(1) : bytes) + ' ' + u[i];
}

function date(secs) {
  return secs ? new Date(secs * 1000).toLocaleDateString() : '—';
}

/* ------------------------------------------------------------ first start --- */

function setupView() {
  const token = new URLSearchParams(location.hash.slice(1)).get('setup') || '';
  const pw = el('input', { type: 'password', autocomplete: 'new-password', minlength: 10 });
  const again = el('input', { type: 'password', autocomplete: 'new-password' });
  const out = el('p', { class: 'msg' });
  const form = el('section', {},
    el('h2', {}, 'Set the admin password'),
    el('p', { class: 'hint' },
      token
        ? 'This password protects this page. At least 10 characters.'
        : 'Open the setup link the server printed in its console when it started.'),
    el('label', {}, el('span', {}, 'Password'), pw),
    el('label', {}, el('span', {}, 'Again'), again),
    action('Save', async () => {
      if (pw.value !== again.value) throw new Error("the passwords don't match");
      await api('/api/setup', { token, password: pw.value });
      history.replaceState(null, '', '/'); // drop the token from the address bar
    }, out, 'primary'),
    out);
  main.replaceChildren(form);
}

function loginView() {
  const pw = el('input', { type: 'password', autocomplete: 'current-password' });
  const out = el('p', { class: 'msg' });
  const go = action('Log in', async () => {
    await api('/api/login', { password: pw.value });
  }, out, 'primary');
  pw.addEventListener('keydown', (e) => { if (e.key === 'Enter') go.click(); });
  main.replaceChildren(el('section', {},
    el('h2', {}, 'Log in'),
    el('label', {}, el('span', {}, 'Admin password'), pw),
    go, out));
  pw.focus();
}

/* --------------------------------------------------------------- sections --- */

function accountsSection(o, net) {
  const out = el('p', { class: 'msg' });
  const pending = o.accounts.filter((a) => a.pending || a.unverified).length;
  const rows = o.accounts.map((a) => {
    const state = a.unverified
      ? el('span', { class: 'tag wait' }, 'waiting for email code')
      : a.pending
        ? el('span', { class: 'tag wait' }, 'waiting for approval')
        : a.encrypted
          ? el('span', { class: 'tag' }, 'encrypted')
          : a.notes === 0 && a.images === 0
            // The first device to connect decides whether it's encrypted.
            ? el('span', { class: 'tag' }, 'new: no device yet')
            : el('span', { class: 'tag' }, 'not encrypted');
    const buttons = [];
    if (a.pending) {
      buttons.push(action('Approve', () => api(`/api/accounts/${encodeURIComponent(a.user)}/approve`, {}), out, 'primary'));
    }
    if (!a.encrypted && !a.pending && !a.unverified) {
      buttons.push(action('Reset password', async () => {
        const p = prompt(`New password for ${a.user} (at least 8 characters). Tell them yourself.`);
        if (!p) return false;
        await api(`/api/accounts/${encodeURIComponent(a.user)}/password`, { password: p });
        message(out, `Password of ${a.user} changed.`);
        return false;
      }, out));
    }
    if (!a.pending && !a.unverified) {
      buttons.push(action('Storage…', async () => {
        const now = a.own_storage ? String(gib(a.storage)) : '';
        const v = prompt(`Storage for ${a.user} in GB. Leave empty for the server's limit (${size(o.quota_bytes)}).`, now);
        if (v === null) return false;
        const gb = v.trim() === '' ? null : Number(v.replace(',', '.'));
        if (gb !== null && !(gb > 0)) {
          message(out, 'Enter a number of GB, or leave it empty.');
          return false;
        }
        await api(`/api/accounts/${encodeURIComponent(a.user)}/storage`, { bytes: gb === null ? null : Math.round(gb * 2 ** 30) });
      }, out));
    }
    buttons.push(action(a.pending ? 'Deny' : 'Remove', async () => {
      const what = a.pending
        ? `Deny ${a.user}'s request?`
        : `Delete ${a.user} and all their notes on this server? Their devices keep their own copies.`;
      if (!confirm(what)) return false;
      await api(`/api/accounts/${encodeURIComponent(a.user)}/remove`, {});
    }, out, 'danger'));
    return el('tr', {},
      el('td', {}, a.user, a.email ? el('div', { class: 'hint' }, a.email) : null),
      el('td', {}, state),
      el('td', {}, a.pending || a.unverified ? '—' : `${size(a.bytes)} of ${size(a.storage)}${a.own_storage ? ' (own limit)' : ''} · ${a.notes} notes · ${a.images} images`),
      el('td', {}, date(a.created)),
      el('td', { class: 'actions' }, buttons));
  });
  // Open codes: accounts the host named whose owner hasn't set a password yet.
  const codes = o.invites.map(([id, exp, user]) => el('tr', {},
    el('td', {}, user || '(any name)'),
    el('td', {}, el('span', { class: 'tag wait' }, 'code not used yet')),
    el('td', {}, 'expires ' + date(exp)),
    el('td', {}),
    el('td', { class: 'actions' },
      action('Revoke', () => api(`/api/invites/${encodeURIComponent(id)}/revoke`, {}), out, 'danger'))));
  const name = el('input', { autocomplete: 'off', placeholder: 'username', size: 20 });
  const home = net.home_url || 'http://<this computer\'s address>:8787';
  const online = net.status && net.status.state === 'on' ? net.status.url : null;
  const generate = action('Generate code', async () => {
    const user = name.value.trim();
    const r = await api('/api/invites', { user });
    await show();
    // The code is shown once: put it where the re-rendered page left room for it.
    document.getElementById('code-out')?.replaceWith(el('div', { class: 'code-box' },
      el('p', {}, 'Give ', el('strong', {}, user), ' these, then they set their own password:'),
      el('p', { class: 'code' }, r.code),
      el('p', {}, 'In ', el('strong', {}, 'Mara Sync'), ': Sync → Server → ', el('strong', {}, 'I have an account code'),
        ' → server address, username ', el('code', {}, user), ', this code, and a new password.'),
      el('p', { class: 'hint' }, 'Server address: ', el('code', {}, home), ' at home',
        online ? [', or ', el('code', {}, online), ' from anywhere'] : ' (or your internet address, e.g. your tunnel\'s https name)',
        '. The code works once, for 7 days, and only for this username. It is shown only now.')));
    return false;
  }, out, 'primary');
  name.addEventListener('keydown', (e) => { if (e.key === 'Enter') generate.click(); });
  const all = rows.concat(codes);
  return el('section', {},
    el('h2', {}, `Accounts (${o.accounts.length}${pending ? `, ${pending} waiting` : ''})`),
    all.length
      ? el('table', {}, el('tr', {}, el('th', {}, 'Name'), el('th', {}, 'State'), el('th', {}, 'Stored'), el('th', {}, 'Since'), el('th', {})), all)
      : el('p', { class: 'hint' }, 'No accounts yet: add yours below.'),
    el('h2', {}, 'Add an account'),
    el('p', { class: 'hint' },
      'Choose the username; you get a one-time code for it. Its owner (you, for your own account) enters both in Mara Sync and chooses the password there: this page never sees it.'),
    el('div', { class: 'row' }, name, generate),
    el('div', { id: 'code-out' }),
    out);
}

function signupSection(o) {
  const out = el('p', { class: 'msg' });
  const modes = [
    ['request', 'Anyone may ask; I approve each account (recommended)'],
    ['invite', 'Only people I give a code (Add an account)'],
    ['open', 'Anyone, at once'],
  ];
  const select = el('select', {}, modes.map(([v, t]) =>
    el('option', { value: v, selected: v === o.signup }, t)));
  return el('section', {},
    el('h2', {}, 'Who can create accounts'),
    el('div', { class: 'row' }, select,
      action('Save', async () => {
        if (select.value === 'open') {
          if (!o.total_bytes) {
            // Open sign-up needs a limit for all accounts together (the server insists).
            const gb = prompt(`Anyone who finds this server can then create an account and store notes on it: up to ${o.max_accounts} accounts × ${size(o.quota_bytes)}. Set a total for all accounts together, in GB:`, '20');
            if (gb === null) return false;
            const total = Number(gb.replace(',', '.'));
            if (!(total > 0)) throw new Error('enter a number of GB');
            await api('/api/limits', {
              max_accounts: o.max_accounts, max_pending: o.max_pending, quota_bytes: o.quota_bytes,
              quota_notes: o.quota_notes, quota_images: o.quota_images, total_bytes: Math.round(total * 2 ** 30),
            });
          } else if (!confirm(`Anyone who finds this server can then create an account and store notes on it (${size(o.total_bytes)} for all accounts together). Continue?`)) {
            return false;
          }
        }
        await api('/api/signup', { mode: select.value });
      }, out, 'primary')),
    o.signup === 'open' && !o.total_bytes
      ? el('p', { class: 'msg err' }, 'Open sign-up without a total storage limit: strangers could fill the disk. Set one under Limits.')
      : null,
    out);
}

function mailSection(o) {
  const out = el('p', { class: 'msg' });
  const m = o.mail || { host: '', port: 465, user: '', from: '' };
  const host = el('input', { value: m.host, placeholder: 'smtp.example.com', size: 28 });
  const port = el('input', { class: 'num', value: m.port, type: 'number', min: 1, max: 65535 });
  const user = el('input', { value: m.user, autocomplete: 'off', size: 28 });
  const pass = el('input', { type: 'password', autocomplete: 'new-password', placeholder: o.mail ? '(unchanged)' : '', size: 28 });
  const from = el('input', { value: m.from, placeholder: 'Mara <you@example.com>', size: 28 });
  const preset = el('select', {
    onchange: () => {
      const p = o.mail_presets[preset.value];
      if (p) { host.value = p[1]; port.value = p[2]; }
    },
  }, el('option', { value: '' }, 'Fill in for…'), o.mail_presets.map((p, i) => el('option', { value: i }, p[0])));
  const to = el('input', { type: 'email', placeholder: 'you@example.com', size: 28 });
  return el('section', {},
    el('h2', {}, 'Email verification'),
    el('p', { class: 'hint' },
      'New accounts must confirm an email address with a mailed code. Your server sends it through an email account you own (for Gmail, create an "app password").'),
    el('label', {}, el('input', {
      type: 'checkbox', checked: o.email_verification,
      onchange: async (e) => {
        try { await api('/api/verify-email', { on: e.target.checked }); await show(); }
        catch (err) { e.target.checked = !e.target.checked; message(out, err.message, true); }
      },
    }), ' Require a verified email address for new accounts'),
    el('div', { class: 'row' }, preset),
    el('label', {}, el('span', {}, 'Mail server'), host, ' port ', port),
    el('label', {}, el('span', {}, 'Username'), user),
    el('label', {}, el('span', {}, 'Password'), pass),
    el('label', {}, el('span', {}, 'Sender'), from),
    action('Save mail account', () => api('/api/mail', {
      host: host.value, port: Number(port.value), user: user.value, password: pass.value, from: from.value,
    }), out, 'primary'),
    el('div', { class: 'row' }, to, action('Send test email', async () => {
      await api('/api/mail/test', { to: to.value });
      message(out, 'Sent. Check the inbox (and the spam folder).');
      return false;
    }, out)),
    out);
}

function limitsSection(o) {
  const out = el('p', { class: 'msg' });
  const f = {
    max_accounts: el('input', { class: 'num', type: 'number', min: 1, value: o.max_accounts }),
    max_pending: el('input', { class: 'num', type: 'number', min: 0, value: o.max_pending }),
    quota: el('input', { class: 'num', type: 'number', min: 0.01, step: 0.5, value: gib(o.quota_bytes) }),
    notes: el('input', { class: 'num', type: 'number', min: 1, value: o.quota_notes }),
    images: el('input', { class: 'num', type: 'number', min: 0, value: o.quota_images }),
    total: el('input', { class: 'num', type: 'number', min: 0, step: 1, value: o.total_bytes ? gib(o.total_bytes) : '', placeholder: 'no limit' }),
  };
  return el('section', {},
    el('h2', {}, 'Limits'),
    el('label', {}, el('span', {}, 'Accounts'), f.max_accounts),
    el('label', {}, el('span', {}, 'Waiting requests'), f.max_pending),
    el('label', {}, el('span', {}, 'Storage per account'), f.quota, ' GB'),
    el('label', {}, el('span', {}, 'Notes per account'), f.notes),
    el('label', {}, el('span', {}, 'Images per account'), f.images),
    el('label', {}, el('span', {}, 'All accounts together'), f.total, ' GB'),
    action('Save limits', () => api('/api/limits', {
      max_accounts: Number(f.max_accounts.value),
      max_pending: Number(f.max_pending.value),
      quota_bytes: Math.round(Number(f.quota.value) * 2 ** 30),
      quota_notes: Number(f.notes.value),
      quota_images: Number(f.images.value),
      total_bytes: f.total.value ? Math.round(Number(f.total.value) * 2 ** 30) : null,
    }), out, 'primary'),
    out);
}

/** Ports: saved in config.json, used from the next start (a running server can't move). */
function portsSection(o) {
  const out = el('p', { class: 'msg' });
  const now = o.ports_now;
  const rows = [
    ['devices', 'Devices (sync)', 'every network interface; what Mara Sync and tunnels connect to'],
    ['admin', 'This admin page', 'this computer only'],
    ['https', 'HTTPS (internet access)', 'forward the router\'s port 443 here'],
  ];
  const f = {};
  const changed = rows.some(([k]) => now[k] != null && now[k] !== o.ports[k]);
  return el('section', {},
    el('h2', {}, 'Ports'),
    rows.map(([k, label, hint]) => {
      f[k] = el('input', { class: 'num', type: 'number', min: 1, max: 65535, value: o.ports[k] });
      return el('label', {}, el('span', {}, label), f[k], el('small', { class: 'hint' }, ' ' + hint));
    }),
    changed
      ? el('p', { class: 'hint' }, 'Saved ports differ from the ones in use: restart the server to apply them.')
      : null,
    action('Save ports', async () => {
      await api('/api/ports', { devices: Number(f.devices.value), admin: Number(f.admin.value), https: Number(f.https.value) });
    }, out, 'primary'),
    el('p', { class: 'hint' }, 'Used from the next start. A new admin port moves this page: the server prints its address when it starts.'),
    out);
}

function dataSection(o) {
  const out = el('p', { class: 'msg' });
  const d = o.data_folder;
  const path = el('input', { type: 'text', spellcheck: 'false', placeholder: 'full path of an empty or new folder', value: d.move_to || '' });
  return el('section', {},
    el('h2', {}, 'Data folder'),
    el('p', {}, 'Notes, images, accounts and settings are in ', el('code', {}, d.path), ` (notes and images: ${size(d.stored)}).`),
    d.move_error ? el('p', { class: 'msg err' }, `The last move failed, nothing was lost: ${d.move_error}`) : null,
    d.move_to
      ? el('p', { class: 'hint' }, 'Moves to ', el('code', {}, d.move_to), ' at the next start: restart the server. Its console shows the progress.')
      : null,
    el('label', {}, el('span', {}, 'Move to'), path),
    el('div', { class: 'row' },
      action('Move at next start', async () => {
        await api('/api/data-folder', { path: path.value });
      }, out, 'primary'),
      d.move_to ? action('Cancel move', async () => { await api('/api/data-folder', { path: null }); }, out) : null),
    el('p', { class: 'hint' },
      'At the next start the server copies everything there, checks it, then deletes the old copy (it needs room for one copy while moving). The old folder keeps a pointer, so the launcher, services and commands that name it still work. If anything fails, it keeps the old folder.'),
    out);
}

function passwordSection() {
  const out = el('p', { class: 'msg' });
  const old = el('input', { type: 'password', autocomplete: 'current-password' });
  const next = el('input', { type: 'password', autocomplete: 'new-password' });
  return el('section', {},
    el('h2', {}, 'Admin password'),
    el('label', {}, el('span', {}, 'Current'), old),
    el('label', {}, el('span', {}, 'New'), next),
    action('Change', async () => {
      await api('/api/password', { old: old.value, new: next.value });
      message(out, 'Changed. Other browsers must log in again.');
      return false;
    }, out),
    out);
}

let internetTimer = null;

/** Internet access (plan 0021 step 5). Re-renders itself while a setup runs. */
function internetSection(net) {
  clearTimeout(internetTimer);
  const out = el('p', { class: 'msg' });
  const box = el('section', { id: 'internet' }, el('h2', {}, 'Internet access'));
  const st = net.status;
  const refresh = async () => {
    try {
      const next = internetSection(await api('/api/internet'));
      document.getElementById('internet')?.replaceWith(next);
    } catch (e) { message(out, e.message, true); }
  };
  if (!st) {
    box.append(el('p', { class: 'hint' },
      `This server was started with --https${net.address ? ' for ' + net.address : ''}: it manages internet access itself.`));
    return box;
  }
  if (st.state === 'working') {
    box.append(el('p', {}, el('span', { class: 'tag wait' }, 'setting up'), ' ', st.step, '…'),
      el('p', { class: 'hint' }, 'This can take a minute.'),
      action('Cancel', () => api('/api/internet/stop', {}), out, 'danger'), out);
    internetTimer = setTimeout(refresh, 2000);
    return box;
  }
  if (st.state === 'on') {
    box.append(
      el('p', {}, el('span', { class: 'tag' }, 'on'), ' Devices anywhere connect to ', el('span', { class: 'code' }, st.url)),
      el('p', { class: 'hint' }, st.router
        ? 'Your router forwards port 443 here while the server runs. The certificate renews by itself.'
        : 'Port 443 is forwarded by hand. The certificate renews by itself.'),
      action('Turn off', async () => {
        if (!confirm('Devices outside your home network will stop syncing. Turn off?')) return false;
        await api('/api/internet/stop', {});
      }, out, 'danger'), out);
    return box;
  }
  // Off, or failed.
  const address = el('input', { placeholder: 'your public IP address or domain', size: 32, value: net.address || '' });
  const port = net.plain_port;
  const parts = [
    st.state === 'failed' ? el('pre', { class: 'msg err' }, st.error) : null,
    el('p', { class: 'hint' },
      'Lets your devices sync from anywhere over HTTPS, with a free Let\'s Encrypt certificate that renews by itself.'),
    el('p', {}, action('Set up automatically', () => api('/api/internet/start', {}), out, 'primary'),
      ' asks your router to forward port 443 here (UPnP).'),
    el('details', {},
      el('summary', {}, 'My router can\'t do that: I\'ll forward the port myself'),
      el('ol', {},
        el('li', {}, 'Give this computer a fixed address on your network (your router calls it a DHCP reservation).'),
        el('li', {}, `Forward TCP port 443 from the internet to this computer's port ${net.port}.`),
        el('li', {}, 'Enter your public IP address (your router\'s status page shows it) or a domain name pointing to it:')),
      el('div', { class: 'row' }, address,
        action('Start', () => api('/api/internet/start', { address: address.value }), out, 'primary'))),
    el('details', {},
      el('summary', {}, 'I already have a Cloudflare Tunnel or a website on port 443'),
      el('p', {}, 'Use them: Mara gets its own name next to your existing site, like ',
        el('em', {}, 'notes.example.com'), ', which your tunnel or web server forwards to this server\'s home-network port, ',
        el('strong', {}, String(port)), '. Your existing site keeps working unchanged.'),
      el('p', {}, el('strong', {}, 'Don\'t enter anything above'),
        ': this server needs no setting for it. The name goes into Mara Sync on each device, as the server address.'),
      el('p', {}, el('strong', {}, 'Cloudflare Tunnel: '),
        'in the Cloudflare dashboard, open your tunnel (Zero Trust → Networks → Tunnels) and add a public hostname: your Mara name, service type HTTP, URL ',
        el('code', {}, `localhost:${port}`),
        ' (or this computer\'s network address and port, if the tunnel runs on another computer). One tunnel carries many names, so your existing ones are unaffected; or make a second tunnel just for Mara. With a config file instead, add before the catch-all rule:'),
      el('pre', { class: 'snippet' }, `- hostname: notes.example.com\n  service: http://localhost:${port}`),
      el('p', {}, el('strong', {}, 'Web server on port 443: '),
        'add a site for your Mara name that forwards to this server. Caddy (gets the certificate itself):'),
      el('pre', { class: 'snippet' }, `notes.example.com {\n    reverse_proxy localhost:${port}\n}`),
      el('p', {}, 'nginx (certificate for the new name as for your site; raise the upload limit, or images fail):'),
      el('pre', { class: 'snippet' },
        `server {\n    listen 443 ssl;\n    server_name notes.example.com;\n    # ssl_certificate … as for your site\n    client_max_body_size 100m;\n    location / {\n        proxy_pass http://localhost:${port};\n        proxy_read_timeout 120s;\n    }\n}`),
      el('p', {}, 'Devices then connect to ', el('code', {}, 'https://notes.example.com'),
        '. Cloudflare sees what passes through its tunnel, so prefer encrypted accounts there.'),
      el('p', { class: 'hint' },
        'Through a tunnel or proxy, every device seems to come from the same address, so the limits on wrong passwords count everyone together.')),
    el('p', { class: 'hint' },
      'Can\'t forward ports (some providers share one address among customers)? See "When port forwarding can\'t work" in SELF_HOSTING.md.'),
    out,
  ];
  // Element.append prints null as text: leave empty parts out.
  box.append(...parts.filter(Boolean));
  return box;
}

/* ------------------------------------------------------------------- main --- */

async function show() {
  const s = await api('/api/state');
  document.getElementById('logout').hidden = !s.logged_in;
  if (s.setup_needed) return setupView();
  if (!s.logged_in) return loginView();
  const [o, net] = await Promise.all([api('/api/overview'), api('/api/internet')]);
  document.getElementById('version').textContent = 'version ' + o.version;
  // Email verification is paused (untried with real mail, user 2026-12-07): its section
  // shows only where it's already on, so it can be turned off.
  const mail = o.email_verification ? [mailSection(o)] : [];
  main.replaceChildren(accountsSection(o, net), internetSection(net), signupSection(o), ...mail, limitsSection(o), portsSection(o), dataSection(o), passwordSection());
}

document.getElementById('logout').addEventListener('click', async () => {
  await api('/api/logout', {});
  show();
});

show().catch((e) => message(main, e.message, true));
