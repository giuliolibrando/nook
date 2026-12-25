import { tr } from "../../lib/i18n.svelte";
import type { ConnectionDetailDto } from "../../lib/types";
import { EMPTY_RULE, type PendingRule, withRule } from "./ConnAdvancedSection.svelte";

type Variable = ConnectionDetailDto["local_variables"][number];
type Property = ConnectionDetailDto["custom_properties"][number];

/** The rows of a form that have been typed but not added yet. */
export interface PendingRows {
  addingVariable: boolean;
  variable: Variable;
  addingProperty: boolean;
  property: Property;
  rule: PendingRule;
}

const EMPTY_VARIABLE: Variable = { name: "", value: "", is_secret: false, description: null };
const EMPTY_PROPERTY: Property = { name: "", value: "", property_type: "text" };

export function emptyRows(): PendingRows {
  return {
    addingVariable: false,
    variable: { ...EMPTY_VARIABLE },
    addingProperty: false,
    property: { ...EMPTY_PROPERTY },
    rule: { ...EMPTY_RULE },
  };
}

type Added = [draft: ConnectionDetailDto, rows: PendingRows];

export function withVariable(draft: ConnectionDetailDto, rows: PendingRows): Added {
  const variable = { ...rows.variable, name: rows.variable.name.trim() };
  return [
    { ...draft, local_variables: [...draft.local_variables, variable] },
    { ...rows, addingVariable: false, variable: { ...EMPTY_VARIABLE } },
  ];
}

export function withProperty(draft: ConnectionDetailDto, rows: PendingRows): Added {
  const property = { ...rows.property, name: rows.property.name.trim() };
  return [
    { ...draft, custom_properties: [...draft.custom_properties, property] },
    { ...rows, addingProperty: false, property: { ...EMPTY_PROPERTY } },
  ];
}

/** Adds the rows that were typed but not added; or says what one of them still needs. */
export function withPendingRows(draft: ConnectionDetailDto, rows: PendingRows): Added | string {
  const { variable, property, rule } = rows;
  if (rows.addingVariable && !variable.name.trim() && variable.value) {
    return tr("Give the new variable a name");
  }
  if (rows.addingProperty && !property.name.trim() && property.value) {
    return tr("Give the new property a name");
  }
  const hasName = Boolean(rule.name.trim());
  if (hasName !== Boolean(rule.pattern.trim())) {
    return hasName
      ? tr("Give the new highlight rule a pattern")
      : tr("Give the new highlight rule a name");
  }
  let added: Added = [draft, rows];
  if (rows.addingVariable && variable.name.trim()) added = withVariable(...added);
  if (rows.addingProperty && property.name.trim()) added = withProperty(...added);
  return hasName ? [withRule(added[0], rule), { ...added[1], rule: { ...EMPTY_RULE } }] : added;
}
