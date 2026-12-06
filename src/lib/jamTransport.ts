// Транспорт Jam: Together (mashiro-релей + LAN) из yandex-music-client.
// Руст-модуль владеет сокетами/шифрованием; фронтенд шлёт payloads и слушает события.

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { JamSyncPayload } from './jamSync';

export type JamTransportKind = 'mashiro' | 'lan';

export interface TogetherPeer {
  id: number;
  nick: string;
}

export interface TogetherStatus {
  mode: 'off' | 'host' | 'guest';
  port: number;
  nick: string;
  address: string | null;
  selfId: number;
  peers: TogetherPeer[];
}

export interface RelayPeer {
  id: number;
  nick: string;
}

export interface RelayStatus {
  connected: boolean;
  address: string;
  room: string;
  invite: string;
  nick: string;
  selfId: number;
  host: number;
  peers: RelayPeer[];
  ping: number;
}

export interface TogetherMessage {
  from: number;
  nick: string;
  payload: JamSyncPayload | null;
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw new Error(typeof e === 'string' ? e : 'Ошибка вызова ядра');
  }
}

/** LAN-режим: прямой TCP между участниками (работает и через Radmin/VPN-локалку) */
export const lanApi = {
  host: (nick: string, port?: number | null) =>
    call<TogetherStatus>('together_host', { nick, port: port ?? null }),
  join: (address: string, nick: string) =>
    call<TogetherStatus>('together_join', { address, nick }),
  leave: () => call<TogetherStatus>('together_leave'),
  send: (payload: unknown) => call<void>('together_send', { payload }),
  status: () => call<TogetherStatus>('together_status'),
  peerAddress: (id: number) => call<string | null>('together_peer_address', { id }),
  logPath: () => call<string>('together_log_path'),
};

/** Релей mashiro-together: анонимный вход по сид-фразе, payload шифруется на клиенте */
export const relayApi = {
  create: (address: string, nick: string, invite?: string) =>
    call<RelayStatus>('together_relay_create', { address, nick, invite: invite ?? null }),
  join: (address: string, nick: string, invite: string) =>
    call<RelayStatus>('together_relay_join', { address, nick, invite }),
  leave: () => invoke<void>('together_relay_leave'),
  send: (payload: unknown) => invoke<void>('together_relay_send', { payload }),
  handoff: (to: number) => invoke<void>('together_relay_handoff', { to }),
  serverStart: (port: number, useTunnel?: boolean) =>
    invoke<{
      address: string;
      port: number;
      upnp_external_ip?: string | null;
      upnp_mapped?: boolean;
      tunnel_url?: string | null;
    }>('relay_server_start', { port, useTunnel: useTunnel ?? null }),
  serverStop: () => invoke<void>('relay_server_stop'),
  serverRunning: () => invoke<number | null>('relay_server_running'),
  serverLocalIp: () => invoke<string | null>('relay_server_local_ip'),
  serverLocalIps: () => invoke<{ ip: string; label: string }[]>('relay_server_local_ips'),
  status: () => invoke<RelayStatus>('together_relay_status'),
  seedExists: () => invoke<boolean>('together_relay_seed_exists'),
  seedShow: () => invoke<string | null>('together_relay_seed_show'),
  seedSet: (phrase: string) => invoke<string>('together_relay_seed_set', { phrase }),
  seedNew: (words: 12 | 24 = 12) => invoke<string>('together_relay_seed_new', { words }),
  seedForget: () => invoke<void>('together_relay_seed_forget'),
  identity: () => invoke<string | null>('together_relay_identity'),
  invite: (short = false) => invoke<string>('together_relay_invite', { short }),
};

export function emptyRelayStatus(): RelayStatus {
  return {
    connected: false,
    address: '',
    room: '',
    invite: '',
    nick: '',
    selfId: 0,
    host: 0,
    peers: [],
    ping: 0,
  };
}

export function onTogetherMessage(
  handler: (message: TogetherMessage) => void,
): Promise<UnlistenFn> {
  return listen<TogetherMessage>('together://message', (event) => handler(event.payload));
}

export function onRelayMessage(handler: (message: TogetherMessage) => void): Promise<UnlistenFn> {
  return listen<TogetherMessage>('together://relay-message', (event) => handler(event.payload));
}

export function onRelayTunnelStatus(handler: (status: string) => void): Promise<UnlistenFn> {
  return listen<string>('together://relay-tunnel-status', (event) => handler(event.payload));
}

export function onTogetherStatus(handler: (status: TogetherStatus) => void): Promise<UnlistenFn> {
  return listen<TogetherStatus>('together://status', (event) => handler(event.payload));
}

export function onRelayStatus(handler: (status: RelayStatus) => void): Promise<UnlistenFn> {
  return listen<RelayStatus>('together://relay-status', (event) => handler(event.payload));
}

export function onRelayJoined(handler: (peer: { id: number; nick: string }) => void): Promise<UnlistenFn> {
  return listen<{ id: number; nick: string }>('together://relay-joined', (event) => handler(event.payload));
}

export function onTogetherJoined(handler: (peer: { id: number; nick: string }) => void): Promise<UnlistenFn> {
  return listen<{ id: number; nick: string }>('together://joined', (event) => handler(event.payload));
}

export function onRelayClosed(handler: (closed: { reason: string }) => void): Promise<UnlistenFn> {
  return listen<{ reason: string }>('together://relay-closed', (event) => handler(event.payload));
}

export function onTogetherClosed(handler: (closed: { reason: string }) => void): Promise<UnlistenFn> {
  return listen<{ reason: string }>('together://closed', (event) => handler(event.payload));
}

export function onTogetherLog(handler: (log: { target: string; message: string }) => void): Promise<UnlistenFn> {
  return listen<{ target: string; message: string }>('together://log', (event) => handler(event.payload));
}

export interface WsRelayCallbacks {
  onMessage: (from: string, nick: string, payload: unknown) => void;
  onPeerJoined?: (peerId: string) => void;
  onPeerLeft?: (peerId: string) => void;
  onClockSample?: (c0: number, s: number, c1: number) => void;
  onClosed?: (reason: string) => void;
}

export function normalizeRelayWsUrl(rawUrl: string, roomCode: string): string {
  let base = rawUrl.trim();
  if (!/^wss?:\/\//i.test(base)) {
    const isLocal = /^(localhost|127\.0\.0\.1|\[::1\])(:\d+)?(\/|$)/i.test(base);
    base = `${isLocal ? 'ws' : 'wss'}://${base}`;
  }
  const u = new URL(base);
  u.searchParams.set('room', roomCode.trim().toUpperCase());
  return u.toString();
}

let activeWs: WebSocket | null = null;
let activeWsNick = 'Участник';
let activePingTimer: ReturnType<typeof setInterval> | null = null;

export const wsRelay = {
  connect(
    relayUrl: string,
    roomCode: string,
    nick: string,
    callbacks: WsRelayCallbacks,
  ): Promise<{ peerId: string }> {
    this.disconnect();
    activeWsNick = nick.trim() || 'Участник';
    const wsUrl = normalizeRelayWsUrl(relayUrl, roomCode);

    return new Promise((resolve, reject) => {
      let settled = false;
      let myPeerId = '';
      const ws = new WebSocket(wsUrl);
      activeWs = ws;

      const timer = setTimeout(() => {
        if (!settled) {
          settled = true;
          try {
            ws.close();
          } catch {
            // ignore
          }
          reject(new Error('Релей-сервер не ответил вовремя'));
        }
      }, 8000);

      const sendPing = () => {
        if (ws.readyState === WebSocket.OPEN) {
          try {
            ws.send(JSON.stringify({ type: 'clock_ping', c0: Date.now() }));
          } catch {
            // ignore
          }
        }
      };

      ws.onopen = () => {
        sendPing();
        activePingTimer = setInterval(sendPing, 5000);
        try {
          ws.send(JSON.stringify({ kind: 'hello', nick: activeWsNick }));
        } catch {
          // ignore
        }
        // Если сервер не шлёт welcome (старый worker.js), всё равно резолвим через 350мс,
        // только если сокет действительно остался открытым
        setTimeout(() => {
          if (!settled && ws.readyState === WebSocket.OPEN) {
            settled = true;
            clearTimeout(timer);
            resolve({ peerId: myPeerId || `p-${Date.now()}` });
          }
        }, 350);
      };

      ws.onmessage = (event) => {
        try {
          const msg = JSON.parse(String(event.data));
          if (msg?.type === 'error') {
            const errText = typeof msg.message === 'string' ? msg.message : 'Ошибка протокола релей-сервера';
            if (!settled) {
              settled = true;
              clearTimeout(timer);
              try { ws.close(); } catch {}
              reject(new Error(errText));
            } else {
              callbacks.onClosed?.(errText);
            }
            return;
          }
          if (msg?.type === 'welcome' && typeof msg.peerId === 'string') {
            myPeerId = msg.peerId;
            if (!settled) {
              settled = true;
              clearTimeout(timer);
              resolve({ peerId: myPeerId });
            }
            return;
          }
          if (msg?.type === 'clock_pong' && typeof msg.c0 === 'number' && typeof msg.s === 'number') {
            callbacks.onClockSample?.(msg.c0, msg.s, Date.now());
            return;
          }
          if (msg?.type === 'peer_joined' && typeof msg.peerId === 'string') {
            callbacks.onPeerJoined?.(msg.peerId);
            return;
          }
          if (msg?.type === 'peer_left' && typeof msg.peerId === 'string') {
            callbacks.onPeerLeft?.(msg.peerId);
            return;
          }
          const from = typeof msg?._from === 'string' ? msg._from : 'peer';
          const senderNick = typeof msg?._nick === 'string' ? msg._nick : 'Участник';
          callbacks.onMessage(from, senderNick, msg);
        } catch {
          // ignore invalid json
        }
      };

      ws.onerror = () => {
        if (!settled) {
          settled = true;
          clearTimeout(timer);
          reject(new Error('Не удалось подключиться к релей-серверу'));
        }
      };

      ws.onclose = (ev) => {
        clearTimeout(timer);
        if (activePingTimer) {
          clearInterval(activePingTimer);
          activePingTimer = null;
        }
        if (activeWs === ws) {
          activeWs = null;
        }
        if (!settled) {
          settled = true;
          reject(new Error(ev.reason || 'Соединение с релеем закрыто'));
          return;
        }
        callbacks.onClosed?.(ev.reason || 'Соединение закрыто');
      };
    });
  },

  send(payload: Record<string, unknown>) {
    if (activeWs && activeWs.readyState === WebSocket.OPEN) {
      activeWs.send(JSON.stringify({ ...payload, _nick: activeWsNick }));
    }
  },

  disconnect() {
    if (activePingTimer) {
      clearInterval(activePingTimer);
      activePingTimer = null;
    }
    if (activeWs) {
      try {
        activeWs.onclose = null;
        activeWs.close();
      } catch {
        // ignore
      }
      activeWs = null;
    }
  },
};
