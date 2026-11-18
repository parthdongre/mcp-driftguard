import { useEffect, useState } from 'react';
import { Dialog } from './Dialog';
import { secondsLeft } from './engine-events';
import type { PendingAsk } from './types';

export type AskAnswer = { decision: 'allow' | 'deny'; scope: 'once' | 'session' | 'version' };

function useNow(): number {
  const [now, setNow] = useState(Date.now());
  useEffect(() => { const timer = setInterval(() => setNow(Date.now()), 1000); return () => clearInterval(timer); }, []);
  return now;
}

/** A call is waiting for a person. Closing the window never allows it; the request times out as a denial. */
export function AskPrompt({ ask, waiting, busy, error, onAnswer, onLater }: {
  ask: PendingAsk; waiting: number; busy: boolean; error: string;
  onAnswer: (ask: PendingAsk, answer: AskAnswer) => void; onLater: () => void;
}) {
  const left = secondsLeft(ask, useNow());
  const app = ask.client && ask.client !== 'direct' ? ask.client : 'An AI app';
  return <Dialog title={`${app} wants to run ${ask.tool_name}`} onClose={onLater}>
    <div className="ask-prompt">
      <p className="dialog-copy">{ask.reason}</p>
      <dl className="ask-facts">
        <div><dt>Server</dt><dd>{ask.server_id ?? 'unknown'}</dd></div>
        <div><dt>Tool</dt><dd>{ask.tool_name}</dd></div>
        <div><dt>Arguments</dt><dd>{ask.preview ? <code className="ask-arguments">{ask.preview}</code> : 'None shown'}</dd></div>
      </dl>
      <p className={`ask-timer ${left <= 10 ? 'urgent' : ''}`} role="timer" aria-live="off">
        {left > 0 ? `Denied automatically in ${left} s if nobody answers.` : 'This request has expired and the call was not made.'}
      </p>
      {waiting > 1 ? <p className="small muted">{waiting - 1} more {waiting === 2 ? 'request is' : 'requests are'} waiting.</p> : null}
      {error ? <div className="error-banner" role="alert"><span>{error}</span></div> : null}
      <div className="dialog-actions ask-actions">
        <button className="button danger-outline" disabled={busy || left === 0} autoFocus
          onClick={() => onAnswer(ask, { decision: 'deny', scope: 'once' })}>Deny</button>
        <button className="button subtle" disabled={busy || left === 0}
          onClick={() => onAnswer(ask, { decision: 'allow', scope: 'once' })}>Allow once</button>
        <button className="button subtle" disabled={busy || left === 0}
          onClick={() => onAnswer(ask, { decision: 'allow', scope: 'session' })}>Allow this session</button>
        <button className="button primary" disabled={busy || left === 0}
          onClick={() => onAnswer(ask, { decision: 'allow', scope: 'version' })}>Always allow this version</button>
      </div>
      <p className="small muted">A changed definition asks again. Closing this window does not allow the call.</p>
    </div>
  </Dialog>;
}
