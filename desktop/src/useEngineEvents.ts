import { useEffect, useReducer } from 'react';
import { hasNativeBridge } from './bridge';
import { initialEngineState, parseEngineEvent, reduceEngineEvent } from './engine-events';
import type { EngineEvent, EngineState } from './engine-events';

/** Subscribes to the native shell's engine events. Outside the native app it stays idle. */
export function useEngineEvents(enabled: boolean): EngineState {
  const [state, dispatch] = useReducer(
    (current: EngineState, event: EngineEvent) => reduceEngineEvent(current, event), initialEngineState);
  useEffect(() => {
    if (!enabled || !hasNativeBridge()) return;
    let stop: (() => void) | undefined;
    let cancelled = false;
    void import('@tauri-apps/api/event').then(({ listen }) =>
      listen<unknown>('driftguard-event', message => {
        const event = parseEngineEvent(message.payload);
        if (event) dispatch(event);
      })).then(unlisten => { if (cancelled) unlisten(); else stop = unlisten; })
      // Without events the screens keep polling, so a failure here costs only speed.
      .catch(() => undefined);
    return () => { cancelled = true; stop?.(); };
  }, [enabled]);
  return state;
}
