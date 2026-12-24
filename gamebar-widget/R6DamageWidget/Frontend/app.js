/* Report data is populated by the Rust IPC bridge. */
let sampleMatch = null;
let matchReport = null;
let reportStatus = { status: "initializing", message: null };
const svgPaths = {
  head: "M531.14,163.49c0,41.41-63.1,187.15-140.93,187.15s-140.93-146.28-140.93-187.15C249.27,73.2,312.37,0,390.21,0s140.93,73.2,140.93,163.49Z",
  left_leg: "M222.43,915.91l-103.05,809.83c-4.81,37.63,25.85,70.8,65.43,70.8h0c31.71,0,58.93-21.62,64.78-51.47l162.59-828.35-189.75-.81Z",
  right_leg: "M557.99,916.72l103.05,809.02c4.81,37.63-25.85,70.8-65.43,70.8h0c-31.71,0-58.93-21.62-64.78-51.47l-162.59-828.35h189.75Z",
  torso: "M556.39,893.18H227.25c0-113.23-4.63-312.42,5.74-353.4l-14.42-188.05c13.68-1.79,68.81-9.86,85.82-12.24,4.69,8.95,13.88,23.36,27.83,36.46,14.2,13.35,35.18,25.62,57.41,26.75.73.04,1.46.06,2.18.06.72,0,1.45-.03,2.18-.06,22.23-1.13,41.27-12.62,55.47-25.97,13.95-13.1,25.68-27.51,30.37-36.46,17.01,2.38,68.06,8.29,82.01,10.11l-13.45,189.37c10.37,40.97,7.99,240.19,7.99,353.43Z",
  left_arm: "M201.55,356.67c-12.89,7.87-30.36,20.23-50.49,40.45-68.1,68.4-82.7,154.19-113.45,324.29-6.56,36.28-18.94,104.57-36.75,201.07-5.51,29.88,16.01,57.66,44.38,57.21h0c20.28-.32,37.78-15.27,42.64-36.41,10.78-46.93,30.76-130.57,52.62-204.88,7.71-26.21,16.67-80.29,39.75-127.64,5.13-10.52,31.82-63.94,35.99-68.62-.74-34.6-13.43-153.57-14.7-185.48Z",
  right_arm: "M578.87,356.67c12.89,7.87,30.36,20.23,50.49,40.45,68.1,68.4,82.7,154.19,113.45,324.29,6.56,36.28,18.94,104.57,36.75,201.07,5.51,29.88-16.01,57.66-44.38,57.21h0c-20.28-.32-37.78-15.27-42.64-36.41-10.78-46.93-30.76-130.57-52.62-204.88-7.71-26.21-16.67-80.29-39.75-127.64-5.13-10.52-31.82-63.94-35.99-68.62.74-34.6,13.43-153.57,14.7-185.48Z",
};

const regionGroups = {
  head: "head",
  torso: "body",
  left_arm: "body",
  right_arm: "body",
  left_leg: "legs",
  right_leg: "legs",
};

function skullIcon(className = "skull-icon") {
  return `<svg class="${className}" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" aria-hidden="true"><path d="M128 16C70.65 16 24 60.86 24 116c0 34.1 18.27 66 48 84.28V216a16 16 0 0 0 16 16h8a4 4 0 0 0 4-4v-27.73a8.17 8.17 0 0 1 7.47-8.25a8 8 0 0 1 8.53 8v28a4 4 0 0 0 4 4h16a4 4 0 0 0 4-4v-27.75a8.17 8.17 0 0 1 7.47-8.25a8 8 0 0 1 8.53 8v28a4 4 0 0 0 4 4h8a16 16 0 0 0 16-16v-15.74C213.73 182 232 150.1 232 116c0-55.14-46.65-100-104-100M92 152a20 20 0 1 1 20-20a20 20 0 0 1-20 20m72 0a20 20 0 1 1 20-20a20 20 0 0 1-20 20Z"/></svg>`;
}

const state = {
  tab: "you",
  round: null,
  selectedFight: null,
  pinnedFight: null,
  selectedPlayer: null,
  pinnedPlayer: null,
  selectedTimeline: null,
};

const content = document.querySelector("#report-content");
const footerHint = document.querySelector("#footer-hint");
const roundLabel = document.querySelector(".round-label");
const roundOptions = document.querySelector(".round-options");
const roundToggle = document.querySelector(".round-toggle");
const loadReplayButton = document.querySelector(".load-replay");
const statusBadge = document.querySelector(".header-sample");
const gameAssetMap = window.statsntGameAssetMap || {};
roundLabel.textContent = "Round —";
let fightOpenTimer;
let fightCloseTimer;
let lobbyOpenTimer;
let lobbyCloseTimer;

function displayValue(value, fallback = "—") {
  return value == null || value === "" ? fallback : value;
}

function knownNumber(value) {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function damageHitCounts(items) {
  return items.reduce((counts, item) => {
    for (const [region, count] of Object.entries(item.hitLocations || {})) {
      counts[region] = (counts[region] || 0) + Number(count || 0);
    }
    return counts;
  }, {});
}

function damageLethalRegion(region) {
  const normalized = String(region || "").toLowerCase();
  if (["upper_torso", "lower_torso", "pelvis"].includes(normalized)) return "torso";
  if (["left_thigh", "left_foot"].includes(normalized)) return "left_leg";
  if (["right_thigh", "right_foot"].includes(normalized)) return "right_leg";
  return normalized;
}

function playerHealthStatus(player) {
  if (player.healthState === "alive" && player.health != null) {
    return `Alive · ${player.health} HP`;
  }
  if (player.healthState) return `Status: ${player.healthState}`;
  if (player.health != null) return `Health: ${player.health} HP`;
  return "Status unavailable";
}

function operatorImage(operator, label, extraClass = "") {
  const identifier = String(operator || "").trim();
  const title = escapeHtml(label || operator || "Unknown operator");
  if (!identifier) {
    return `<span class="operator-fallback ${extraClass}" title="${title}"><span aria-hidden="true">?</span></span>`;
  }
  const slug = identifier.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
  const src = `./siege/operators/${encodeURIComponent(slug)}.svg`;
  return `<span class="operator-fallback ${extraClass}" title="${title}"><img src="${src}" alt="" onerror="this.replaceWith(document.createTextNode('?'))"></span>`;
}

function escapeHtml(value) {
  return String(value).replace(/[&<>"']/g, character => ({
    "&": "&amp;",
    "<": "&lt;",
    ">": "&gt;",
    "\"": "&quot;",
    "'": "&#39;",
  })[character]);
}

function renderSilhouette(hits = {}, killingZone = null, mode = "individual", width = 24, height = 50, countsSide = "right", highlightAll = false) {
  const total = Object.values(hits).reduce((sum, value) => sum + Number(value || 0), 0);
  const grouped = {
    head: Number(hits.head || 0),
    body: Number(hits.torso || 0) + Number(hits.left_arm || 0) + Number(hits.right_arm || 0),
    legs: Number(hits.left_leg || 0) + Number(hits.right_leg || 0),
  };
  const killGroup = regionGroups[killingZone] || null;
  const pathMarkup = Object.entries(svgPaths).map(([region, d]) => {
    const regionGroup = regionGroups[region] || region;
    let hit = false;
    let lethal = false;
    if (highlightAll) {
      hit = true;
      lethal = Boolean(killingZone);
    } else if (mode === "grouped") {
      hit = grouped[regionGroup] > 0;
      lethal = killGroup === regionGroup;
    } else {
      hit = Number(hits[region] || 0) > 0;
      lethal = killingZone === region;
    }
    return `<path class="hit-zone${hit ? " highlight" : ""}${lethal ? " lethal" : ""}" data-region="${region}" d="${d}"></path>`;
  }).join("");
  const countMarkup = mode === "grouped" && total > 1
    ? `<span>${grouped.head}</span><span>${grouped.body}</span><span>${grouped.legs}</span>`
    : `<span>${total}</span>`;
  return `<span class="silhouette-box" style="width:${width}px;height:${height}px"><svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 780.42 1796.54" aria-label="${total} hit${total === 1 ? "" : "s"}">${pathMarkup}</svg><span class="sil-counts${countsSide === "left" ? " left" : ""}">${countMarkup}</span></span>`;
}

function assetGlyph(kind, assetId = null) {
  if (assetId != null && String(assetId) !== "") {
    const path = gameAssetPath(assetId);
    return `<img class="game-asset" src="${path}" alt="" onerror="this.replaceWith(Object.assign(document.createElement('span'),{className:'missing-asset',textContent:'◇'}))">`;
  }
  const glyphs = { bullet: "⌖", explosive: "▧", toxic: "☠", electric: "ϟ", flash: "✦", gadget: "◇" };
  return `<span class="asset-placeholder" aria-hidden="true">${glyphs[kind] || "◇"}</span>`;
}

function gameAssetPath(assetId) {
  const rawId = String(assetId);
  let fileName = rawId.toUpperCase();
  if (/^\d+$/.test(rawId)) {
    fileName = BigInt(rawId).toString(16).toUpperCase();
  }
  return `./siege/game-assets/${fileName}.webp`;
}

function mappedGameAssetId(kind, gameId, name) {
  const mapping = gameAssetMap[kind];
  const id = String(gameId || "").trim();
  if (id && mapping?.byGameId?.[id]) return mapping.byGameId[id];
  const normalizedName = weaponKey(name);
  return normalizedName ? mapping?.byName?.[normalizedName] || null : null;
}

function renderDamageSource(item) {
  const label = displayValue(item.source, "Source unavailable");
  const iconKind = item.sourceKind === "gadget" ? "gadgets" : "weapons";
  const iconId = item.sourceKind === "weapon" || item.sourceKind === "gadget"
    ? item.sourceIconId || mappedGameAssetId(iconKind, item.weaponId || item.sourceId, item.source)
    : null;
  const icon = iconId ? assetGlyph(iconKind, iconId) : "";
  return `<span class=\"source-icon\" title=\"${escapeHtml(label)}\">${icon || `<span class=\"source-name\">${escapeHtml(label)}</span>`}</span>`;
}

function weaponKey(value) {
  return String(value || "").toLowerCase().replace(/[^a-z0-9]/g, "");
}

function renderFightWeapon(fight) {
  const outgoingWeapons = (fight.outgoingDamage || []).filter(item => item.sourceKind === "weapon" && item.source);
  const incomingWeapons = (fight.incomingDamage || []).filter(item => item.sourceKind === "weapon" && item.source);
  const lethalWeapon = outgoingWeapons.find(item => item.lethal === true)?.source
    || incomingWeapons.find(item => item.lethal === true)?.source;
  const weaponSources = outgoingWeapons.length ? outgoingWeapons : incomingWeapons;
  const preferred = fight.weapon
    || lethalWeapon
    || (() => {
      const counts = new Map();
      for (const item of weaponSources) {
        const key = weaponKey(item.source);
        if (!key) continue;
        const entry = counts.get(key) || { name: item.source, count: 0, hits: 0 };
        entry.count += 1;
        entry.hits += Number(item.hits || 1);
        counts.set(key, entry);
      }
      let best = null;
      for (const entry of counts.values()) {
        if (!best || entry.hits > best.hits || (entry.hits === best.hits && entry.count > best.count)) best = entry;
      }
      return best?.name || null;
    })()
    || weaponSources[0]?.source
    || null;
  const weapon = weaponKey(preferred);
  const matchingDamage = (fight.outgoingDamage || []).find(item =>
    item.sourceKind === "weapon" && weaponKey(item.source) === weapon
  ) || (fight.incomingDamage || []).find(item => item.sourceKind === "weapon" && weaponKey(item.source) === weapon)
    || outgoingWeapons[0] || incomingWeapons[0];
  const gadgetIconId = mappedGameAssetId("gadgets", null, preferred);
  const iconId = matchingDamage?.sourceIconId ||
    mappedGameAssetId("weapons", fight.weaponId, preferred) ||
    (matchingDamage && mappedGameAssetId("weapons", matchingDamage.weaponId || matchingDamage.sourceId, matchingDamage.source)) ||
    gadgetIconId;
  const icon = iconId ? assetGlyph(gadgetIconId && iconId === gadgetIconId ? "gadgets" : "weapon", iconId) : "";
  return `<span class="asset-name">${icon}<span class="weapon-name">${displayValue(preferred)}</span></span>`;
}

function renderFights() {
  const fights = sampleMatch.fights;
  const dealt = fights.reduce((sum, fight) => sum + (knownNumber(fight.outgoing) || 0), 0);
  const converted = fights.length && dealt
    ? Math.round(((knownNumber(fights[0].outgoing) || 0) / dealt) * 100)
    : 0;
  content.innerHTML = `
    <div class="sample-page">
      <div class="fights-heading">
        <span class="outgoing">OUTGOING</span>
        <span class="converted"><strong>${converted}%</strong> DMG CONVERTED</span>
        <span class="incoming">INCOMING</span>
      </div>
      ${fights.length ? fights.map(fight => `
        <div class="fight-entry" data-fight-entry="${fight.id}">
        <article class="fight-row" data-fight="${fight.id}" tabindex="0" aria-label="Fight with ${fight.opponent}">
          <div class="fight-damage"><strong>${displayValue(fight.outgoing)}</strong>${fight.outgoingLethal ? "<small>KILLED</small>" : ""}</div>
          ${renderSilhouette(fight.outgoingHits, fight.outgoingLethal, "grouped", 40, 40, "left")}
          ${operatorImage(fight.operator, fight.opponent)}
          <div class="fight-mid">
            ${renderFightWeapon(fight)}
            <span class="player-name">${displayValue(fight.opponent)}</span>
          </div>
          ${renderSilhouette(fight.incomingHits, fight.incomingLethal, "grouped", 40, 40)}
          <div class="fight-damage"><strong>${displayValue(fight.incoming)}</strong>${fight.incomingLethal ? "<small>KILLED YOU</small>" : ""}</div>
        </article>
        </div>`).join("") : '<div class="empty-note">No fight data for this round</div>'}
    </div>`;
  footerHint.textContent = "Hover a fight for the breakdown";
  content.querySelectorAll("[data-fight-entry]").forEach(entry => {
    const id = entry.dataset.fightEntry;
    const row = entry.querySelector("[data-fight]");
    entry.addEventListener("mouseenter", () => {
      clearTimeout(fightCloseTimer);
      if (!state.pinnedFight) {
        clearTimeout(fightOpenTimer);
        fightOpenTimer = setTimeout(() => showFightDetail(id, entry), 175);
      }
    });
    entry.addEventListener("mouseleave", () => {
      clearTimeout(fightOpenTimer);
      if (!state.pinnedFight) {
        fightCloseTimer = setTimeout(() => hideFightDetail(id, entry), 175);
      }
    });
    row.addEventListener("click", () => {
      if (state.pinnedFight === id) {
        state.pinnedFight = null;
        hideFightDetail(id, entry);
      } else {
        state.pinnedFight = id;
        showFightDetail(id, entry);
      }
    });
    row.addEventListener("keydown", event => {
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        row.click();
      }
    });
  });
}

function showFightDetail(id, entry) {
  const fight = sampleMatch.fights.find(item => item.id === id);
  if (!fight) return;
  content.querySelectorAll(".fight-entry").forEach(other => {
    other.querySelector(".fight-row")?.classList.toggle("selected", other === entry);
  });
  document.querySelectorAll("body > .fight-detail, body > .player-detail").forEach(panel => panel.remove());
  state.selectedFight = id;
  document.body.insertAdjacentHTML("beforeend", renderFightDetail(fight));
  const panel = document.querySelector("body > .fight-detail");
  if (!panel) return;
  panel.dataset.popupKey = id;
  placeHoverPanel(panel, entry.querySelector(".fight-row"));
  panel.addEventListener("mouseenter", () => clearTimeout(fightCloseTimer));
  panel.addEventListener("mouseleave", () => {
    if (!state.pinnedFight) fightCloseTimer = setTimeout(() => hideFightDetail(id, entry), 175);
  });
  panel.querySelectorAll(".chart-hit").forEach(dot => {
    dot.addEventListener("mouseenter", () => {
      const label = panel.querySelector(".chart-hover-label");
      if (label) label.textContent = dot.dataset.label;
    });
  });
}

function hideFightDetail(id, entry) {
  if (state.pinnedFight === id) return;
  document.querySelector(`body > .fight-detail[data-popup-key="${id}"]`)?.remove();
  entry.querySelector(".fight-row")?.classList.remove("selected");
  if (state.selectedFight === id) state.selectedFight = null;
}

function placeHoverPanel(panel, anchor) {
  const appRect = document.querySelector("#app").getBoundingClientRect();
  const anchorRect = anchor.getBoundingClientRect();
  const panelWidth = Math.min(340, window.innerWidth - 16);
  const left = Math.max(8, Math.min(appRect.left + (appRect.width - panelWidth) / 2, window.innerWidth - panelWidth - 8));
  panel.style.position = "fixed";
  panel.style.zIndex = "1000";
  panel.style.width = `${panelWidth}px`;
  panel.style.maxHeight = `${Math.max(100, window.innerHeight - 16)}px`;
  panel.style.overflowY = "auto";
  panel.style.margin = "0";
  panel.style.left = `${left}px`;
  panel.style.top = "8px";
  const panelHeight = panel.getBoundingClientRect().height;
  const below = anchorRect.bottom + 4;
  const top = below + panelHeight <= window.innerHeight - 8
    ? below
    : Math.max(8, anchorRect.top - panelHeight - 4);
  panel.style.top = `${top}px`;
}

function renderFightDetail(fight) {
  const chartWidth = 315;
  const chartHeight = 75;
  const stepPath = values => values.map((hp, i) => {
    const point = `${14 + i * 70} ${chartHeight - 8 - hp * 0.53}`;
    if (i === 0) return `M${point}`;
    return `H${14 + i * 70} V${chartHeight - 8 - hp * 0.53}`;
  }).join(" ");
  const rows = (items) => items.length ? items.map(item => `
    <div class="damage-detail-row">
      <span><strong>${displayValue(item.amount)}</strong><br><span class="range">${displayValue(item.range)} <b>↓ ${displayValue(item.height)}</b></span></span>
      <span>${renderSilhouette(item.hitLocations || (item.hits ? { torso: item.hits } : {}), item.lethal === true ? damageLethalRegion(item.hitRegion) : null, "individual", 32, 32, "right", item.damageType != null && item.damageType !== "bullet")}</span>
      ${renderDamageSource(item)}
    </div>`).join("") : `<div class="empty-note">No damage recorded</div>`;
  const survival = fight.outcome === "lost"
    ? "LOST"
    : fight.won === true
      ? fight.survivalHealth == null ? "WON" : `WON ON ${fight.survivalHealth} HP`
      : fight.won === false ? "SURVIVED" : "UNKNOWN";
  return `<div class="fight-detail">
    <div class="duel-title"><span class="duel-vs">DUEL vs</span><strong>${displayValue(fight.opponent)}</strong><span class="survival">${survival}</span></div>
    <div class="duel-stats">
      <div class="duel-stat"><strong>${fight.firstHit}</strong><span>First hit</span></div>
      <div class="duel-stat"><strong>${fight.hitBack}</strong><span>They hit back</span></div>
      <div class="duel-stat"><strong>${fight.length}</strong><span>Fight length</span></div>
    </div>
    <div class="chart-title"><span>HEALTH OVER TIME</span><span class="legend"><span class="you-hp">YOUR HP</span><span class="enemy-hp">THEIR HP</span></span></div>
    <svg class="health-chart" viewBox="0 0 ${chartWidth} ${chartHeight}" role="img" aria-label="Health over time duel chart">
      <path d="M12 12H${chartWidth - 3} M12 38H${chartWidth - 3} M12 64H${chartWidth - 3}" stroke="rgb(255 255 255 / 9%)" stroke-dasharray="2 3"/>
      <path d="${stepPath(fight.enemyHp)}" fill="none" stroke="hsl(var(--color-siege-orange))" stroke-width="2" stroke-linejoin="round"/>
      <path d="${stepPath(fight.yourHp)}" fill="none" stroke="hsl(var(--color-siege-blue))" stroke-width="2" stroke-linejoin="round"/>
      <circle class="chart-hit" cx="105" cy="31" r="3" fill="hsl(var(--color-siege-orange))" data-label="2:33 · ${fight.opponent} hit you"/>
      <circle class="chart-hit" cx="105" cy="38" r="3" fill="hsl(var(--color-siege-blue))" data-label="2:33 · You hit ${fight.opponent}"/>
      <circle class="chart-hit" cx="210" cy="64" r="3" fill="hsl(var(--color-siege-blue))" data-label="2:31 · Final hit"/>
    </svg>
    <div class="chart-hover-label">Hover the chart for each hit, when and where it landed</div>
    <div class="damage-side-title">YOU DEALT</div>
    <div class="damage-table-title"><span>DAMAGE</span><span>HITS</span><span>SOURCE</span></div>
    ${rows(fight.outgoingDamage)}
    <div class="damage-side-title taken">YOU RECEIVED</div>
    <div class="damage-table-title"><span>DAMAGE</span><span>HITS</span><span>SOURCE</span></div>
    ${rows(fight.incomingDamage)}
    <div class="damage-types"><span class="damage-types-label">DAMAGE TYPES</span>${fight.damageTypes.map(type => `<span class="damage-type" title="${type}">${assetGlyph(type)}</span>`).join("")}</div>
  </div>`;
}

function renderLobby() {
  content.innerHTML = `
    <div class="sample-page">
      ${sampleMatch.teams.map(team => {
        const total = team.players.reduce((sum, player) => sum + (knownNumber(player.dealt) || 0), 0);
        const sorted = [...team.players].sort((a, b) => {
          const aDamage = knownNumber(a.dealt);
          const bDamage = knownNumber(b.dealt);
          if (aDamage == null) return bDamage == null ? 0 : 1;
          if (bDamage == null) return -1;
          return bDamage - aDamage;
        });
        return `<section class="lobby-team team-${team.color || "unknown"}">
          <div class="lobby-heading"><i class="team-dot"></i><strong>${displayValue(team.label || team.teamName, "UNKNOWN TEAM")}</strong></div>
          <div class="lobby-columns">
            <span class="name-head"></span><span class="damage-head">DAMAGE</span><span class="taken-head">TAKEN</span><span class="kills-head">K</span><span class="avg-head">AVG</span>
          </div>
          ${sorted.map(player => {
            const playerDamage = knownNumber(player.dealt);
            const share = total && playerDamage != null ? (playerDamage / total) * 100 : 0;
            return `<div class="player-entry" data-player-entry="${player.id}"><div class="player-row" data-player="${player.id}" tabindex="0">
              <i class="team-stripe"></i>
              ${operatorImage(player.operator, player.name, "operator-small")}
              <span class="player-name-cell${player.id === sampleMatch.localPlayerId ? " local" : ""}">${displayValue(player.name)}</span>
              <span class="damage-share"><i class="share-track"><i class="share-fill" style="width:${share}%"></i></i><strong>${displayValue(player.dealt)}</strong></span>
              <span class="player-col taken">${displayValue(player.taken)}</span>
              <span class="player-col kills">${displayValue(player.kills)}</span>
              <span class="player-col avg">${displayValue(player.avg)}</span>
            </div></div>`;
          }).join("")}
        </section>`;
      }).join("")}
    </div>`;
  footerHint.textContent = "Hover a player for their round, AVG is across the match";
  content.querySelectorAll("[data-player-entry]").forEach(entry => {
    const id = entry.dataset.playerEntry;
    const row = entry.querySelector("[data-player]");
    entry.addEventListener("mouseenter", () => {
      clearTimeout(lobbyCloseTimer);
      if (!state.pinnedPlayer) {
        clearTimeout(lobbyOpenTimer);
        lobbyOpenTimer = setTimeout(() => showPlayerDetail(id, entry), 175);
      }
    });
    entry.addEventListener("mouseleave", () => {
      clearTimeout(lobbyOpenTimer);
      if (!state.pinnedPlayer) {
        lobbyCloseTimer = setTimeout(() => hidePlayerDetail(id, entry), 175);
      }
    });
    row.addEventListener("click", () => {
      if (state.pinnedPlayer === id) {
        state.pinnedPlayer = null;
        hidePlayerDetail(id, entry);
      } else {
        state.pinnedPlayer = id;
        showPlayerDetail(id, entry);
      }
    });
    row.addEventListener("keydown", event => {
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        row.click();
      }
    });
  });
}

function showPlayerDetail(id, entry) {
  const team = sampleMatch.teams.find(item => item.players.some(player => player.id === id));
  const player = team?.players.find(item => item.id === id);
  if (!team || !player) return;
  content.querySelectorAll(".player-entry").forEach(other => {
    other.querySelector(".player-row")?.classList.toggle("selected", other === entry);
  });
  document.querySelectorAll("body > .player-detail, body > .fight-detail").forEach(panel => panel.remove());
  state.selectedPlayer = id;
  document.body.insertAdjacentHTML("beforeend", renderPlayerDetail(player, team));
  const panel = document.querySelector("body > .player-detail");
  if (!panel) return;
  panel.dataset.popupKey = id;
  placeHoverPanel(panel, entry.querySelector(".player-row"));
  panel.addEventListener("mouseenter", () => clearTimeout(lobbyCloseTimer));
  panel.addEventListener("mouseleave", () => {
    if (!state.pinnedPlayer) lobbyCloseTimer = setTimeout(() => hidePlayerDetail(id, entry), 175);
  });
}

function hidePlayerDetail(id, entry) {
  if (state.pinnedPlayer === id) return;
  document.querySelector(`body > .player-detail[data-popup-key="${id}"]`)?.remove();
  entry.querySelector(".player-row")?.classList.remove("selected");
  if (state.selectedPlayer === id) state.selectedPlayer = null;
}

function renderPlayerDetail(player, team) {
  const fight = sampleMatch.fights.find(item => item.id === player.id);
  const outgoing = fight ? fight.outgoingDamage : player.outgoingDamage || [];
  const incoming = fight ? fight.incomingDamage : player.incomingDamage || [];
  const classTeam = team.color === "orange" ? "enemy" : "";
  const hitRows = items => items.length
    ? items.map(item => `<div class="detail-hit-row"><span class="${classTeam ? "enemy-name" : ""}">${displayValue(item.source, "Source unavailable")}</span><span>${item.lethal === true ? skullIcon() : ""}</span><span class="damage-value">${displayValue(item.amount)}</span></div>`).join("")
    : '<div class="empty-note">No damage breakdown available</div>';
  const teamDamage = team.players.reduce((sum, item) => sum + (knownNumber(item.dealt) || 0), 0);
  const playerDamage = knownNumber(player.dealt);
  const outgoingHits = damageHitCounts(outgoing);
  const incomingHits = damageHitCounts(incoming);
  return `<div class="player-detail">
    <div class="detail-player-head ${classTeam}">${operatorImage(player.operator, player.name, "operator-small")}<span>${displayValue(player.name)}</span><span class="player-status">${playerHealthStatus(player)}</span></div>
    <div class="detail-metrics"><div class="detail-metric"><strong>${displayValue(player.dealt)}</strong><span>Dealt</span></div><div class="detail-metric"><strong>${displayValue(player.taken)}</strong><span>Taken</span></div><div class="detail-metric"><strong>${playerDamage == null || teamDamage === 0 ? "—" : `${Math.round((playerDamage / teamDamage) * 100)}%`}</strong><span>Team share</span></div></div>
    <div class="detail-block"><div>${renderSilhouette(outgoingHits, null, "grouped", 46, 46)}</div><div><span class="detail-section-title">DEALT TO</span>${hitRows(outgoing)}</div></div>
    <div class="detail-block"><div>${renderSilhouette(incomingHits, null, "grouped", 46, 46)}</div><div><span class="detail-section-title">TAKEN FROM</span>${hitRows(incoming)}</div></div>
    <div class="damage-types"><span class="damage-types-label">DAMAGE TYPES</span>${player.damageTypes.map(type => `<span class="damage-type" title="${type}">${assetGlyph(type)}</span>`).join("")}</div>
  </div>`;
}

function renderRound() {
  const rounds = sampleMatch.timeline;
  const selected = state.selectedTimeline;
  const selectedEvent = rounds.find(event => event.key === selected);
  const rows = [
    { key: "you", label: "YOU" },
    { key: "kills", label: "KILLS" },
    { key: "gadgets", label: "GADGETS" },
  ];
  const timeTicks = [
    { label: "3:00", x: 15 },
    { label: "2:00", x: 70 },
  ];
  content.innerHTML = `
    <div class="sample-page">
      <section class="round-section">
        <div class="timeline-title"><span>ROUND TIMELINE</span><span class="timeline-legend"><span><i class="blue"></i>YOURS</span><span><i class="orange"></i>THEIRS</span></span></div>
        ${rows.map(row => `<div class="timeline-row"><span class="timeline-label">${row.label}</span><div class="timeline-track">
          ${row.key === "you" ? '<i class="prep-phase" style="width:12%"></i>' : ""}
          ${rounds.filter(event => event.row === row.key).map(event => timelineMark(event, selected === event.key)).join("")}
        </div></div>`).join("")}
        <div class="timeline-row"><span class="timeline-label"></span><div class="timeline-track">
          ${rounds.filter(event => event.row === "plant").map(event => `<span class="plant-marker" style="left:${event.x}%">◆</span>`).join("")}
        </div></div>
        <div class="timeline-times"><span class="prep-label">PREP</span>${timeTicks.map(tick => `<span style="left:${tick.x}%">${tick.label}</span>`).join("")}</div>
        <div class="timeline-info">${selectedEvent ? renderTimelineInfo(selectedEvent) : "Hover a mark for the hit or kill, and where it happened"}</div>
      </section>
      ${renderGadgetSection("enemy", "ENEMY GADGETS")}
      ${renderGadgetSection("ally", "YOUR TEAM'S GADGETS")}
      ${sampleMatch.gadgets.some(gadget => gadget.team !== "enemy" && gadget.team !== "ally") ? renderGadgetSection("unknown", "UNASSIGNED GADGET ACTIVITY") : ""}
    </div>`;
  footerHint.textContent = "Hover a gadget to find its hits on the timeline";
  content.querySelectorAll("[data-timeline]").forEach(mark => {
    const key = mark.dataset.timeline;
    mark.addEventListener("mouseenter", () => {
      updateTimelineInfo(key);
    });
    mark.addEventListener("click", () => {
      updateTimelineInfo(state.selectedTimeline === key ? null : key);
    });
  });
  content.querySelectorAll("[data-gadget]").forEach(row => {
    const gadget = sampleMatch.gadgets.find(item => item.id === row.dataset.gadget);
    if (!gadget) return;
    row.addEventListener("mouseenter", () => updateTimelineInfo(gadget.marker));
    row.addEventListener("mouseleave", () => {
      if (state.selectedTimeline === gadget.marker) updateTimelineInfo(null);
    });
  });
}

function timelineMark(event, active) {
  const color = event.team === "blue" ? "blue" : event.team === "orange" ? "orange" : "unknown";
  const isKill = event.kind === "kill";
  const gadgetIconId = event.kind === "gadget"
    ? mappedGameAssetId("gadgets", null, event.label)
    : null;
  const kindClass = isKill
    ? `kill ${color}-mark`
    : event.kind === "gadget"
      ? `gadget ${color}${gadgetIconId ? " has-icon" : ""}`
      : color;
  const localVictim = event.kind === "kill" && event.target === sampleMatch.localPlayer;
  const gadgetIcon = gadgetIconId ? assetGlyph("gadgets", gadgetIconId) : "";
  return `<button type="button" class="timeline-mark ${kindClass}${active ? " active" : ""}${active && localVictim ? " active-local" : ""}" style="left:${event.x}%" data-timeline="${event.key}" aria-label="${event.label}" title="${event.label}">${isKill ? skullIcon() : gadgetIcon}</button>`;
}

function renderTimelineInfo(event) {
  const actorTeam = event.team === "blue" ? "team-blue-text" : event.team === "orange" ? "team-orange-text" : "";
  const action = event.kind === "kill" ? "killed" : event.kind === "hit" ? "hit" : "activity";
  // Adapter details contain exporter diagnostics (for example field=value pairs).
  // Gadget rows already carry their useful name, actor, and activity, so never
  // surface those implementation details as player-facing timeline copy.
  const description = event.kind === "gadget" ? event.label : event.detail || event.room || event.label;
  return `<div class="event-line"><span class="event-clock">${displayValue(event.clock, "")}</span><span>·</span><span class="${actorTeam}">${displayValue(event.actor, "Unattributed player")}</span><span>${action}</span><span class="${actorTeam}">${displayValue(event.target, "Unidentified player")}</span>${event.damage != null ? `<span>·</span><b>${event.damage} dmg</b>` : ""}</div><div>${escapeHtml(displayValue(description))}</div>`;
}

function gadgetActivityLabel(activity) {
  const normalized = String(activity || "").trim().toLowerCase();
  const labels = {
    ability: "activated",
    deploy: "deployed",
    drone: "used drone",
    effect: "affected players",
    heal: "healed",
    player_effect: "affected players",
    reinforcement: "reinforced",
    throw: "threw",
  };
  return labels[normalized] || "";
}

function updateTimelineInfo(key) {
  state.selectedTimeline = key;
  content.querySelectorAll(".timeline-mark").forEach(mark => {
    const active = mark.dataset.timeline === key;
    const event = sampleMatch.timeline.find(item => item.key === key);
    const localVictim = event?.kind === "kill" && event.target === sampleMatch.localPlayer;
    mark.classList.toggle("active", active);
    mark.classList.toggle("active-local", active && localVictim);
  });
  const info = content.querySelector(".timeline-info");
  const event = sampleMatch.timeline.find(item => item.key === key);
  if (info) info.innerHTML = event ? renderTimelineInfo(event) : "Hover a mark for the hit or kill, and where it happened";
}

function renderGadgetSection(team, label) {
  const gadgets = team === "unknown"
    ? sampleMatch.gadgets.filter(gadget => gadget.team !== "enemy" && gadget.team !== "ally")
    : sampleMatch.gadgets.filter(gadget => gadget.team === team);
  return `<section class="gadget-section">
    <div class="gadget-heading"><strong>${label}</strong><span class="damage-col">DMG</span><span class="at-col">AT</span></div>
    ${gadgets.length ? gadgets.map(gadget => {
      const activityOwner = [gadgetActivityLabel(gadget.activity), gadget.owner && `by ${gadget.owner}`].filter(Boolean).join(" · ");
      const location = [gadget.floor, gadget.room].filter(Boolean).join(" · ");
      const description = [activityOwner, location].filter(Boolean).join(" · ");
      const iconId = mappedGameAssetId("gadgets", null, gadget.name);
      const icon = iconId ? assetGlyph("gadgets", iconId) : gadget.glyph ? escapeHtml(gadget.glyph) : "";
      return `<div class="gadget-row" data-team="${team}" data-gadget="${gadget.id}">
      <span class="gadget-icon">${icon}</span>
      <span class="gadget-copy"><strong>${escapeHtml(displayValue(gadget.name, "Unknown gadget"))}</strong><span>${description ? escapeHtml(description) : "—"}</span></span>
      <span class="gadget-damage">${displayValue(gadget.damage)}${gadget.lethal === true ? ` ${skullIcon()}` : ""}</span>
      <span class="gadget-time">${displayValue(gadget.clock)}</span>
    </div>`;
    }).join("") : '<div class="empty-note">No attributed gadget activity this round</div>'}
  </section>`;
}

function render() {
  document.querySelectorAll(".tab").forEach(button => {
    const active = button.dataset.tab === state.tab;
    button.classList.toggle("active", active);
    button.setAttribute("aria-selected", String(active));
  });
  if (!sampleMatch) {
    renderReportStatus();
    return;
  }
  if (state.tab === "you") renderFights();
  else if (state.tab === "lobby") renderLobby();
  else renderRound();
}

function renderRoundOptions() {
  if (!sampleMatch) {
    roundOptions.replaceChildren();
    return;
  }
  roundOptions.innerHTML = sampleMatch.rounds.map(round => {
    const selected = round.id === state.round;
    return `
    <button class="round-option${selected ? " selected" : ""}" type="button" data-round="${round.id}">
      <span>Round ${round.number}</span>${selected ? "<span>✓</span>" : ""}
    </button>`;
  }).join("");
  roundOptions.querySelectorAll("[data-round]").forEach(button => {
    button.addEventListener("click", () => {
      const roundId = button.dataset.round;
      clearHoverPanels();
      state.selectedFight = null;
      state.pinnedFight = null;
      state.selectedPlayer = null;
      state.pinnedPlayer = null;
      state.selectedTimeline = null;
      roundOptions.hidden = true;
      roundToggle.setAttribute("aria-expanded", "false");
      if (!window.damageReportBridge?.selectRound) {
        setReportStatus({ status: "error", message: "Tauri round-selection bridge is unavailable." });
        return;
      }
      setReportStatus({ status: "loading", message: null });
      void window.damageReportBridge.selectRound(roundId);
    });
  });
}

function renderReportStatus() {
  const labels = {
    loading: "Loading report...",
    empty: "No match data available.",
    error: reportStatus.message || "Unable to load the report.",
    ready: "Waiting for report data...",
    initializing: "Initializing replay watcher...",
    watching: "Watching for new replay files...",
    processing: reportStatus.message || "Processing replay...",
    available: "Report available.",
    failed: reportStatus.message || "Replay processing failed.",
  };
  const note = document.createElement("div");
  note.className = "empty-note";
  note.textContent = labels[reportStatus.status] || labels.error;
  if (!sampleMatch) roundLabel.textContent = "Round —";
  content.replaceChildren(note);
  footerHint.textContent = "";
}

function setReportStatus(payload) {
  const allowedStatuses = new Set([
    "loading", "ready", "empty", "error",
    "initializing", "watching", "processing", "available", "failed",
  ]);
  if (!payload || !allowedStatuses.has(payload.status)) {
    reportStatus = { status: "error", message: "Received an invalid report status." };
  } else {
    reportStatus = { status: payload.status, message: payload.message || null };
  }

  const badgeLabels = {
    loading: "LOADING",
    ready: "WAITING",
    empty: "NO DATA",
    error: "ERROR",
    initializing: "INITIALIZING",
    watching: "WATCHING",
    processing: "PROCESSING",
    available: "LIVE",
    failed: "FAILED",
  };
  if (statusBadge) statusBadge.textContent = badgeLabels[reportStatus.status] || "STATUS";

  if (sampleMatch && ["error", "failed"].includes(reportStatus.status)) {
    footerHint.textContent = reportStatus.message || "Replay processing failed.";
    return;
  }
  if (sampleMatch && reportStatus.status === "processing") {
    footerHint.textContent = reportStatus.message || "Processing replay...";
    return;
  }
  if (sampleMatch && ["available", "watching", "ready", "loading"].includes(reportStatus.status)) {
    footerHint.textContent = "";
    render();
    return;
  }
  render();
}

function activateRound(round) {
  state.round = round.id;
  state.selectedFight = null;
  state.pinnedFight = null;
  state.selectedPlayer = null;
  state.pinnedPlayer = null;
  state.selectedTimeline = null;
  roundLabel.textContent = `Round ${displayValue(round.number, round.id)}`;
  sampleMatch = {
    rounds: matchReport.rounds.map(({ id, number }) => ({ id, number: displayValue(number, id) })),
    currentRound: round.number,
    currentRoundId: round.id,
    localPlayerId: matchReport.localPlayerId,
    localPlayer: matchReport.localPlayer,
    teams: matchReport.teams,
    fights: round.fights || [],
    timeline: round.timeline || [],
    gadgets: round.gadgets || [],
  };
  renderRoundOptions();
  render();
}

function receiveMatchReport(report) {
  if (!report || !Array.isArray(report.rounds) || !Array.isArray(report.teams)) {
    setReportStatus({ status: "error", message: "Received an invalid match report." });
    return;
  }
  matchReport = report;
  if (!report.rounds.length) {
    sampleMatch = null;
    setReportStatus({ status: "empty", message: "No rounds are available in this match." });
    return;
  }
  const round = report.rounds.find(item => item.id === report.currentRoundId);
  if (!round) {
    sampleMatch = null;
    setReportStatus({ status: "error", message: "The selected round is missing from the match report." });
    return;
  }
  activateRound(round);
}

function receiveRoundSelected(selection) {
  const round = matchReport?.rounds.find(item => item.id === selection?.roundId);
  if (!round) {
    setReportStatus({ status: "error", message: "Rust selected an unknown round." });
    return;
  }
  state.round = round.id;
  roundLabel.textContent = `Round ${displayValue(round.number, round.id)}`;
  renderRoundOptions();
}

function receiveRoundUpdate(round) {
  if (!matchReport || !round?.id) {
    setReportStatus({ status: "error", message: "Received a round update without a match." });
    return;
  }
  const index = matchReport.rounds.findIndex(item => item.id === round.id);
  if (index < 0) {
    setReportStatus({ status: "error", message: `Received an update for unknown round ${round.id}.` });
    return;
  }
  matchReport.rounds[index] = round;
  if (round.id === state.round || !sampleMatch) activateRound(round);
}

document.addEventListener("report:state", event => setReportStatus(event.detail));
document.addEventListener("report:match", event => receiveMatchReport(event.detail));
document.addEventListener("report:round-selected", event => receiveRoundSelected(event.detail));
document.addEventListener("report:round-updated", event => receiveRoundUpdate(event.detail));

document.querySelectorAll(".tab").forEach(button => {
  button.addEventListener("click", () => {
    clearHoverPanels();
    state.tab = button.dataset.tab;
    state.selectedFight = null;
    state.pinnedFight = null;
    state.selectedPlayer = null;
    state.pinnedPlayer = null;
    state.selectedTimeline = null;
    render();
  });
});

loadReplayButton?.addEventListener("click", () => {
  if (!window.damageReportBridge?.loadReplay) {
    setReportStatus({ status: "error", message: "Tauri replay-loading bridge is unavailable." });
    return;
  }
  void window.damageReportBridge.loadReplay();
});

roundToggle.addEventListener("click", () => {
  roundOptions.hidden = !roundOptions.hidden;
  roundToggle.setAttribute("aria-expanded", String(!roundOptions.hidden));
});

document.addEventListener("click", event => {
  if (!event.target.closest(".round-menu") && !roundOptions.hidden) {
    roundOptions.hidden = true;
    roundToggle.setAttribute("aria-expanded", "false");
  }
});

renderRoundOptions();
render();

function clearHoverPanels() {
  clearTimeout(fightOpenTimer);
  clearTimeout(fightCloseTimer);
  clearTimeout(lobbyOpenTimer);
  clearTimeout(lobbyCloseTimer);
  document.querySelectorAll("body > .fight-detail, body > .player-detail").forEach(panel => panel.remove());
}
