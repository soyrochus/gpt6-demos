"use strict";

// Two simulated installations share a clock and a transient rendezvous in this page.
const deviceNames = {home: "Home Workbench", loft: "East Loft"};
const views = {
  home: {screen: "create", token: ""},
  loft: {screen: "join", token: ""}
};
const invites = [];
let device = "home";
let availability = "both";
let relationship = null;
let connectionNumber = 0;
const other = who => who === "home" ? "loft" : "home";
const available = who => availability !== "server" && availability !== who;
const visibleLocations = () => locations.filter(location => (location.owner || "home") === device);
const isDemoPeer = id => Boolean(relationship && Object.values(relationship.contacts).includes(id));
descriptions.keyChanged = ["Key changed", "warn", "Location key changed", "Sending is paused. Pair again with a fresh invitation to trust the new key."];

function showInvitationWorkspace(show) {
  $("invitations").hidden = !show;
  $("chat").hidden = show;
  $("chatDetails").hidden = show;
  if (show) $("pair").setAttribute("aria-current", "page");
  else $("pair").removeAttribute("aria-current");
}
function openInvitations() {
  closeModal();
  showInvitationWorkspace(true);
  paintChannels();
  renderInvitation();
  $("inviteTitle").focus({preventScroll: true});
}
function switchDevice(who) {
  device = who;
  $("deviceName").textContent = deviceNames[who];
  document.querySelector('input[name="device"][value="' + who + '"]').checked = true;
  active = visibleLocations()[0]?.id;
  openInvitations();
}
function go(screen, invite = null) {
  views[device] = {screen, invite, token: ""};
  openInvitations();
}
function action(id, label, style = "send") {
  return '<button type="button" class="' + style + '" id="' + id + '">' + esc(label) + '</button>';
}
function createInvitation(replaces = null) {
  // The demo prefix and page-local lookup keep these samples outside the product protocol.
  const bytes = crypto.getRandomValues(new Uint8Array(8));
  const suffix = Array.from(bytes, byte => byte.toString(16).padStart(2, "0")).join("");
  const invite = {
    token: "demo-tcc-" + suffix, owner: device, expires: Date.now() + 86400000,
    status: "pending", claimant: null, replaces
  };
  invites.push(invite);
  go("share", invite);
}
function startCreate() {
  const pending = invites.find(invite => invite.owner === device && invite.status === "pending");
  go(pending ? "share" : "create", pending);
}
function handoff(invite) {
  const recipient = other(invite.owner);
  views[recipient] = {screen: "join", token: invite.token, invite: null};
  switchDevice(recipient);
}
async function copyInvitation() {
  const field = $("inviteCode");
  field.focus();
  field.select();
  const hint = $("copyHint");
  hint.hidden = false;
  hint.textContent = "The invitation is selected. Use your device’s Copy command if needed.";
  try {
    await navigator.clipboard.writeText(field.value);
    if (!field.isConnected) return;
    $("copyInvite").textContent = "Copied";
    hint.hidden = true;
    announce("Invitation copied");
  } catch {
    if (!field.isConnected) return;
    field.focus();
    field.select();
    $("copyHint").textContent = "The invitation is selected. Use your device’s Copy command.";
  }
}
function submitInvitation() {
  const token = $("importCode").value.trim();
  const invite = invites.find(item => item.token === token);
  const error = !invite ? "Enter a demo invitation created on this page."
    : invite.owner === device ? "This invitation came from this device. Open it on the other device."
    : invite.expires <= Date.now() ? "This invitation has expired. Ask for a fresh invitation."
    : invite.status === "used" ? "This invitation has already been used. Open the paired location."
    : relationship?.changed && invite.replaces !== relationship ? "The saved location’s key changed. Open its connection details and choose Pair again."
    : null;
  if (error) {
    $("importCode").setAttribute("aria-invalid", "true");
    $("importError").textContent = error;
    $("importCode").focus();
    return;
  }
  // An absent or revoked listener cannot tell a waiting recipient why it is absent.
  invite.claimant = device;
  views[device] = {screen: "waiting", invite, token: ""};
  refreshAvailability();
  $("inviteTitle").focus({preventScroll: true});
}
function finishPairing(invite) {
  invite.status = "used";
  if (!relationship || relationship.changed) {
    if (relationship) {
      for (const id of Object.values(relationship.contacts)) {
        const previous = locations.find(item => item.id === id);
        previous.name = deviceNames[other(previous.owner)] + " (previous key)";
      }
    }
    connectionNumber++;
    const contacts = {};
    for (const who of Object.keys(deviceNames)) {
      const id = who + "-pair-" + connectionNumber;
      contacts[who] = id;
      const peer = other(who);
      locations.push({id, owner: who, name: deviceNames[peer], sig: peer === "home" ? "HW" : "EL", tone: "blue", state: "negotiating"});
      states[id] = "negotiating";
      drafts[id] = "";
      records[id] = [];
    }
    relationship = {contacts, changed: false, ready: false};
    const current = relationship;
    setTimeout(() => {
      if (current !== relationship || current.changed) return;
      current.ready = true;
      refreshAvailability();
    }, 950);
  }
  for (const who of Object.keys(deviceNames)) {
    views[who] = {screen: "paired", invite, token: ""};
  }
  announce("Location paired");
}
function refreshAvailability() {
  for (const invite of invites) {
    if (invite.expires <= Date.now() && invite.status === "pending") invite.status = "expired";
    const allowed = !relationship?.changed || invite.replaces === relationship;
    if (allowed && invite.status === "pending" && invite.claimant && available(invite.owner) && available(invite.claimant)) {
      finishPairing(invite);
    }
  }
  if (relationship && !relationship.changed) {
    for (const id of Object.values(relationship.contacts)) {
      // A rendezvous outage alone cannot interrupt an established direct session.
      if (availability === "home" || availability === "loft") states[id] = "offline";
      else if (availability === "both") states[id] = relationship.ready ? "live" : "negotiating";
      else if (states[id] !== "live") states[id] = "offline";
    }
  }
  if ($("invitations").hidden) draw();
  else { paintChannels(); renderInvitation(); }
}
function renderInvitation() {
  const view = views[device];
  const invite = view.invite;
  let screen = view.screen;
  if (invite && screen === "share" && invite.status !== "pending") screen = invite.status;
  if (invite && screen === "waiting" && invite.expires <= Date.now()) screen = "expired";

  const peer = other(device);
  const recipient = screen === "join" || screen === "waiting";
  const owner = invite?.owner || (recipient ? peer : device);
  const titles = {
    create: ["Invite a location", "Share one invitation through a private channel you trust."],
    share: ["Share your invitation", "Send it to one person. Whoever uses it first can pair a device with yours."],
    join: ["Use an invitation", "Paste the invitation you received to pair this device with its sender."],
    waiting: ["Waiting for inviter", "Keep TinCanClub open. Pairing continues automatically when both devices are available."],
    paired: ["Location paired", "This device will recognize the other location when you connect again."],
    expired: ["Invitation expired", "A fresh invitation is needed to pair these locations."],
    revoked: ["Invitation revoked", "This device has stopped accepting this invitation."]
  };
  if (screen === "waiting" && !available(device)) {
    titles.waiting = ["Waiting for connection", "TinCanClub will keep trying while this invitation is valid."];
  }
  if (screen === "paired" && relationship?.changed) {
    titles.paired = ["Location key changed", "Open the conversation details to review the change before pairing again."];
  }
  const [title, intro] = titles[screen];
  $("inviteTitle").textContent = title;
  $("inviteIntro").textContent = intro;
  $("fromName").textContent = screen === "join" ? "Inviting location" : deviceNames[owner];
  $("toName").textContent = screen === "paired" || recipient ? deviceNames[other(owner)] : "One location";
  const contact = relationship?.contacts[device];
  $("inviteBody").closest(".ticket").dataset.state = screen === "paired" && states[contact] === "live" ? "connected" : "";
  const body = $("inviteBody");
  const secondary = $("inviteSecondary");
  secondary.innerHTML = "";
  if (screen === "create") {
    body.innerHTML = '<h2>One-time invitation</h2><p>Expires in 24 hours. You can revoke it before it’s used.</p>' + action("createInvite", "Create invitation");
    $("createInvite").onclick = () => createInvitation();
  } else if (screen === "share") {
    const status = available(device) ? "Available · waiting for recipient" : "Waiting for connection · retrying automatically";
    body.innerHTML = '<label for="inviteCode">Invitation key</label><div class="code-row"><input readonly id="inviteCode" value="' + esc(invite.token) + '">' + action("copyInvite", "Copy invitation") + '</div><p hidden id="copyHint" role="status"></p><p>Expires ' + esc(new Date(invite.expires).toLocaleString([], {weekday:"short", hour:"2-digit", minute:"2-digit"})) + '</p><p class="invite-status ' + (available(device) ? "available" : "") + '">' + status + '</p>';
    $("copyInvite").onclick = copyInvitation;
    secondary.innerHTML = action("revokeInvite", "Revoke invitation", "link-action") + action("useInvite", "Use an invitation", "link-action");
    $("useInvite").onclick = () => go("join");
    $("revokeInvite").onclick = () => { invite.status = "revoked"; renderInvitation(); $("inviteTitle").focus(); };
  } else if (screen === "join") {
    body.innerHTML = '<form id="joinForm"><label for="importCode">Invitation key</label><textarea id="importCode" autocomplete="off" spellcheck="false" maxlength="2048" placeholder="Paste invitation" required aria-describedby="importError"></textarea><p class="invite-error" id="importError" role="alert"></p><button class="send">Join location</button></form>';
    $("importCode").value = view.token;
    $("importCode").oninput = e => { view.token = e.target.value; e.target.removeAttribute("aria-invalid"); $("importError").textContent = ""; };
    $("joinForm").onsubmit = e => { e.preventDefault(); submitInvitation(); };
  } else if (screen === "waiting") {
    body.innerHTML = '<h2>Invitation received</h2><p class="invite-status">Expires ' + esc(new Date(invite.expires).toLocaleString([], {weekday:"short", hour:"2-digit", minute:"2-digit"})) + '</p>' + action("cancelWait", "Cancel pairing", "link-action");
    $("cancelWait").onclick = () => { invite.claimant = null; go("join"); };
  } else if (screen === "paired") {
    body.innerHTML = '<h2>' + esc(deviceNames[peer]) + '</h2><p class="invite-status ' + (states[contact] === "live" ? "available" : "") + '">' + esc(descriptions[states[contact]][0]) + '</p>' + action("openChat", "Open conversation");
    $("openChat").onclick = () => { choose(contact); $("draft").focus(); };
  } else {
    const own = owner === device;
    body.innerHTML = action("freshInvite", own ? "Create invitation" : "Use another invitation");
    $("freshInvite").onclick = own ? () => createInvitation(invite.replaces) : () => go("join");
  }
  if (screen === "create" || screen === "join" || screen === "paired") {
    const join = screen === "create";
    secondary.innerHTML = (join ? "Already have an invitation? " : "") + action("changeMode", join ? "Use an invitation" : "Invite a location", "link-action");
    $("changeMode").onclick = join ? () => go("join") : startCreate;
  }
  const preview = $("previewActions");
  preview.innerHTML = "";
  if (screen === "share") {
    preview.innerHTML = action("passInvite", "Open on " + deviceNames[peer], "soft") + action("expireInvite", "Simulate expiry", "link-action");
    $("passInvite").onclick = () => handoff(invite);
    $("expireInvite").onclick = () => { invite.expires = Date.now(); refreshAvailability(); };
  }
}
function changeIdentity() {
  if (!isDemoPeer(active) || relationship.changed) return;
  relationship.changed = true;
  for (const id of Object.values(relationship.contacts)) {
    states[id] = "keyChanged";
    locations.find(location => location.id === id).verified = false;
  }
  draw();
  detail();
}
function beginRepair() {
  modal("Pair this location again?", '<p>The key for <strong>' + esc(loc().name) + '</strong> changed. Check with the person through a trusted channel before sharing a fresh invitation.</p><p>Your earlier conversation stays with its original key.</p><div class="dialog-actions">' + action("cancelRepair", "Cancel", "soft") + action("repairInvite", "Create fresh invitation") + '</div>');
  $("cancelRepair").onclick = detail;
  $("repairInvite").onclick = () => {
    createInvitation(relationship);
  };
}
function detail() {
  const contact = loc();
  const state = states[active];
  const changed = state === "keyChanged";
  const trusted = contact.verified ? "Code verified on this device." : "";
  const controls = changed ? (isDemoPeer(active) ? action("rePair", "Pair again") : "<p>Earlier conversation · previous key</p>")
    : (trusted ? '<p>' + trusted + '</p>' : '') + action("verifyContact", "Verify contact", "soft");
  modal("Connection details", '<p><strong>' + esc(contact.name) + '</strong> · ' + esc(descriptions[state][0]) + '</p><p>' + esc(descriptions[state][3]) + '</p>' + controls + '<label for="dialogScenario">Preview a state</label><select id="dialogScenario">' + $("scenario").innerHTML + '</select>');
  $("dialogScenario").value = state;
  $("dialogScenario").disabled = changed;
  $("dialogScenario").onchange = e => { setScenario(e.target.value); detail(); $("dialogScenario").focus(); };
  if ($("rePair")) $("rePair").onclick = beginRepair;
  if ($("verifyContact")) $("verifyContact").onclick = () => {
    const sampleCodes = {studio: "8204 2711 6093", field: "1907 6414 0152", workshop: "5296 8014 7231"};
    const code = sampleCodes[active] || "1849 6321 " + String(connectionNumber).padStart(4, "0");
    modal("Verify contact", '<p>Compare this safety code with <strong>' + esc(contact.name) + '</strong> in person or on a separate trusted channel.</p><code class="safety-code">' + code + '</code><div class="dialog-actions">' + action("verifyBack", "Back", "soft") + action("verifyMatch", "Codes match") + '</div>');
    $("verifyBack").onclick = detail;
    $("verifyMatch").onclick = () => { contact.verified = true; detail(); announce("Code verified on this device"); };
  };
}

document.querySelectorAll('input[name="device"]').forEach(input => input.onchange = () => switchDevice(input.value));
$("availability").onchange = e => { availability = e.target.value; refreshAvailability(); };
// Wake an open invitation at the 24-hour boundary without clearing a partially typed token.
setInterval(() => {
  if (invites.some(invite => invite.status === "pending" && invite.expires <= Date.now()) ||
      (views[device].screen === "waiting" && views[device].invite.expires <= Date.now() && $("cancelWait"))) refreshAvailability();
}, 1000);
openInvitations();
