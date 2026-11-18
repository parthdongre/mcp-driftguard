import type { PendingAsk } from './types';

export type EngineEvent =
  | { event: 'ready' | 'changed' | 'disconnected' }
  | { event: 'asks'; asks: PendingAsk[] };

/** Narrows an unknown payload from the native shell. Anything else is ignored. */
export function parseEngineEvent(payload: unknown): EngineEvent | null {
  if (typeof payload !== 'object' || payload === null) return null;
  const { event, asks } = payload as { event?: unknown; asks?: unknown };
  if (event === 'ready' || event === 'changed' || event === 'disconnected') return { event };
  if (event === 'asks' && Array.isArray(asks)) {
    const valid = asks.filter((ask): ask is PendingAsk => typeof ask === 'object' && ask !== null
      && typeof (ask as PendingAsk).id === 'number' && typeof (ask as PendingAsk).tool_name === 'string');
    return { event: 'asks', asks: valid };
  }
  return null;
}

export interface EngineState { connected: boolean; version: number; asks: PendingAsk[] }
export const initialEngineState: EngineState = { connected: false, version: 0, asks: [] };

/** `version` counts changes, so screens can refresh when it moves. */
export function reduceEngineEvent(state: EngineState, event: EngineEvent): EngineState {
  switch (event.event) {
    case 'ready': return { ...state, connected: true, version: state.version + 1 };
    case 'disconnected': return { ...state, connected: false };
    case 'changed': return { ...state, version: state.version + 1 };
    case 'asks': return { ...state, asks: event.asks };
  }
}

/** How long a screen waits before checking on its own. While events flow it can wait much longer. */
export function fallbackInterval(connected: boolean, activeMs: number): number {
  return connected ? Math.max(activeMs * 12, 30_000) : activeMs;
}

/** Seconds left before a request expires, never below zero. */
export function secondsLeft(ask: Pick<PendingAsk, 'expires_at'>, now: number): number {
  const end = Date.parse(ask.expires_at);
  return Number.isFinite(end) ? Math.max(0, Math.ceil((end - now) / 1000)) : 0;
}
