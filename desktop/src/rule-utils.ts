import { absolutePath } from './connection-utils';
import type { ArgumentRule, BridgeRequest, RuleKind } from './types';

export interface RuleForm {
  server: string; tool: string; kind: RuleKind; arg: string; allow: string; max: string; window: string;
}
export const emptyRuleForm: RuleForm = { server: '', tool: '', kind: 'path_prefix', arg: '', allow: '', max: '10', window: '60' };

export const ruleKindLabel: Record<RuleKind, string> = {
  path_prefix: 'Only these folders', url_host: 'Only these websites', max_calls: 'Limit how often', ask: 'Always ask first',
};

const scope = (value: string, label: string): string => {
  const text = value.trim();
  if (!text || text.length > 128 || /[\u0000-\u001f]/.test(text)) throw new Error(`Enter the ${label}, or * for all.`);
  return text;
};
const lines = (text: string): string[] => [...new Set(text.split(/\r?\n/).map(line => line.trim()).filter(Boolean))];

/** Turns form input into a request, or throws a message the user can act on. */
export function buildRuleRequest(form: RuleForm): BridgeRequest {
  const base = { action: 'set_argument_rule' as const, server_id: scope(form.server, 'server'), tool_name: scope(form.tool, 'tool') };
  switch (form.kind) {
    case 'ask': return { ...base, kind: 'ask', config: {} };
    case 'max_calls': {
      const max = Number(form.max); const window = Number(form.window);
      if (!Number.isInteger(max) || max < 1 || max > 100_000) throw new Error('Choose a call limit from 1 to 100,000.');
      if (!Number.isInteger(window) || window < 1 || window > 86_400) throw new Error('Choose a time window from 1 to 86,400 seconds.');
      return { ...base, kind: 'max_calls', config: { max, window_seconds: window } };
    }
    default: {
      const arg = form.arg.trim();
      if (!arg || arg.length > 128 || !/^(\*|[A-Za-z0-9_$.\-[\]]+)$/.test(arg)) throw new Error('Name the argument to check, such as path or url. Use * for every text value.');
      const allow = lines(form.allow);
      if (!allow.length || allow.length > 64) throw new Error('Add between 1 and 64 allowed entries, one per line.');
      if (form.kind === 'path_prefix') {
        const relative = allow.find(entry => !absolutePath(entry));
        if (relative) throw new Error(`"${relative}" is not an absolute folder path.`);
      } else {
        const bad = allow.find(entry => !/^(\*\.)?[A-Za-z0-9]([A-Za-z0-9-]*[A-Za-z0-9])?(\.[A-Za-z0-9]([A-Za-z0-9-]*[A-Za-z0-9])?)*$/.test(entry));
        if (bad) throw new Error(`"${bad}" is not a website name. Use names such as docs.example.com or *.example.com, without https://.`);
      }
      return { ...base, kind: form.kind, arg, config: { allow } };
    }
  }
}

/** One line describing what a rule does. */
export function describeRule(rule: ArgumentRule): string {
  const target = `${rule.tool_name === '*' ? 'every tool' : rule.tool_name} on ${rule.server_id === '*' ? 'every server' : rule.server_id}`;
  switch (rule.kind) {
    case 'ask': return `Ask before running ${target}.`;
    case 'max_calls': return `At most ${rule.config.max} calls in ${rule.config.window_seconds} seconds for ${target}.`;
    case 'path_prefix': return `${target} may only use "${rule.arg}" inside ${(rule.config.allow ?? []).join(', ')}.`;
    case 'url_host': return `${target} may only reach ${(rule.config.allow ?? []).join(', ')} through "${rule.arg}".`;
  }
}
