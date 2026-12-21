import type { Ref } from "react";

import { Menu } from "@base-ui/react/menu";
import { Check, ChevronDown, Plus } from "lucide-react";

import type { Household } from "../../../shared/api";

import styles from "./settings-page.module.css";

type Choice = Pick<Household, "id" | "name">;

export function SettingsHouseholdSwitcher({
  household,
  households,
  open,
  onOpenChange,
  onSelect,
  onCreate,
  triggerRef,
}: {
  household: Choice;
  households: readonly Choice[];
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  onSelect: (id: string) => void;
  onCreate: () => void;
  triggerRef?: Ref<HTMLButtonElement>;
}) {
  return (
    <Menu.Root open={open} onOpenChange={onOpenChange}>
      <Menu.Trigger className="household-switch" ref={triggerRef}>
        <span className="household-name">{household.name}</span>
        <ChevronDown size={15} aria-hidden="true" />
      </Menu.Trigger>
      <Menu.Portal>
        <Menu.Positioner className="floating-positioner" align="end" sideOffset={6}>
          <Menu.Popup className={"household-menu " + styles.householdMenu}>
            {households.map((item) => (
              <Menu.Item
                key={item.id}
                className="household-option"
                aria-current={item.id === household.id ? "true" : undefined}
                onClick={() => onSelect(item.id)}
              >
                <span className={"household-menu-label " + styles.householdMenuLabel}>
                  {item.name}
                </span>
                {item.id === household.id && <Check size={14} aria-hidden="true" />}
              </Menu.Item>
            ))}
            <Menu.Separator className="household-menu-divider" />
            <Menu.Item className="household-menu-create" onClick={onCreate}>
              <Plus size={15} aria-hidden="true" />
              <span>家計簿を追加</span>
            </Menu.Item>
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}
