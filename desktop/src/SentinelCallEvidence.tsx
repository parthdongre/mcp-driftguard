import type { ToolDefinition } from './types';
import { changeClassLabel } from './change-summary';

export interface CallReceipt {
  version: number;
  call_id: number;
  decision: string;
  reason: string;
  observed?: { sha256?: string | null; review_revision?: number | null };
  baseline?: { sha256?: string | null; approval_event_id?: number | null } | null;
  approval?: { source: string; mode?: string | null; event_id?: number | null } | null;
  change?: { class: string; event_id?: number | null } | null;
  prompt?: { outcome: string; ask_id?: number | null; reused?: boolean };
  delivery: string;
  outcome: string;
  incomplete?: boolean;
}
export interface CallEvidence {
  definition?: ToolDefinition | null;
  receipt?: CallReceipt | null;
  approved_definition?: ToolDefinition | null;
  current_policy: string;
  evidence_links?: Array<{ relation: string; event_id: number }>;
}
const deliveryLabels: Record<string, string> = {
  withheld: 'Withheld before dispatch', response_received: 'Response received', unknown: 'Delivery unknown',
};
const eligibilityLabels: Record<string, string> = {
  gateway_inactive: 'Approved version · gateway not running',
  version_eligible: 'Eligible version', tool_blocked: 'Blocked', server_stopped: 'Server stopped',
  version_quarantined: 'Quarantined version', version_not_approved: 'Version requires approval',
};
const evidenceLinkLabels: Record<string, string> = {
  human_baseline: 'Human baseline',
  change_classification: 'Change classification',
  version_approval: 'Version approval',
  call_decision: 'Call decision',
  call_outcome: 'Call outcome',
};
export const definitionPreview = (definition: ToolDefinition) => {
  const text = JSON.stringify(definition, null, 2);
  return text.length > 32768 ? text.slice(0, 32768) + '\n… Preview truncated' : text;
};
export function SentinelCallEvidence({ evidence }: { evidence: CallEvidence }) {
  const receipt = evidence.receipt;
  return <section aria-label="Recorded decision evidence" className="sentinel-receipt">
    {receipt?.version === 1 ? <>
      <h4>Decision at the time</h4>
      <p>{receipt.decision === 'allowed' ? 'Allowed' : receipt.decision === 'denied' ? 'Denied' : 'Decision unavailable'} · {deliveryLabels[receipt.delivery] ?? 'Delivery unknown'}</p>
      {receipt.delivery === 'response_received' ? <p>The configured upstream replied. For hosted connections, this records the local broker response.</p> : null}
      {receipt.incomplete ? <p role="status">Some recorded evidence is unavailable.</p> : null}
      {receipt.approval ? <p>Approval source {receipt.approval.source}{receipt.approval.mode ? ` · ${receipt.approval.mode}` : ''}</p> : null}
      {receipt.prompt ? <p>Call permission {({ not_reached: 'check not reached', not_required: 'no prompt required', allowed_once: 'allowed once', allowed_session: 'allowed for the session', allowed_version: 'allowed for this version', denied: 'denied', expired: 'expired' } as Record<string, string>)[receipt.prompt.outcome] ?? 'unavailable'}{receipt.prompt.reused ? ' · remembered permission' : ''}</p> : null}
      {receipt.change ? <p>{changeClassLabel[receipt.change.class as keyof typeof changeClassLabel] ?? 'Change classification unavailable'}</p> : null}
      <dl>
        <dt>Human-approved version</dt><dd><code>{receipt.baseline?.sha256 ?? 'Unavailable'}</code></dd>
        <dt>Version evaluated</dt><dd><code>{receipt.observed?.sha256 ?? 'Unavailable'}</code></dd>
      </dl>
    </> : <p>Detailed decision evidence unavailable for this call.</p>}
    {evidence.evidence_links?.length ? <>
      <h4>Audit references</h4>
      <ul>{evidence.evidence_links.map(({ relation, event_id }) =>
        <li key={relation}>{evidenceLinkLabels[relation] ?? 'Recorded event'} · Event {event_id}</li>
      )}</ul>
    </> : null}
    {evidence.definition || evidence.approved_definition ? <details>
      <summary>Compare tool definitions</summary>
      <div className="sentinel-definition-comparison">
        <div><h5>Human-approved definition</h5>{evidence.approved_definition
          ? <pre>{definitionPreview(evidence.approved_definition)}</pre> : <p>Approved definition unavailable.</p>}</div>
        <div><h5>Definition evaluated</h5>{evidence.definition
          ? <pre>{definitionPreview(evidence.definition)}</pre> : <p>Evaluated definition unavailable.</p>}</div>
      </div>
    </details> : null}
    <h4>Current version eligibility</h4>
    <p>{eligibilityLabels[evidence.current_policy] ?? 'Eligibility unavailable'}</p>
    <p>Request checks, permissions and session checks apply when a new call is made.</p>
  </section>;
}
