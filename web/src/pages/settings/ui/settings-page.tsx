import { Tabs } from "@base-ui/react/tabs";
import { useEffect, type ReactNode } from "react";

import { householdMemberId, type Household } from "../../../shared/api";
import { errorMessage } from "../../../shared/lib";
import { useSettingsChangeTracking } from "../model/settings-change-tracking";
import { useSettingsMutations } from "../model/settings-mutations";
import {
  defaultSettingsTab,
  settingsTabs,
  useSettingsNavigation,
  type SettingsTab,
} from "../model/settings-navigation";
import { ManageCategoriesSection } from "./manage-categories-section";
import { ManageDefaultAllocationSection } from "./manage-default-allocation-section";
import { ManageHouseholdInvitations } from "./manage-household-invitations";
import { ManageMerchantAliases } from "./manage-merchant-aliases";
import { ManagePaymentIdentifiers } from "./manage-payment-identifiers";
import { SettingsDeleteSection, SettingsExportSection } from "./settings-data-section";
import { SettingsMembersSection } from "./settings-members-section";
import { SettingsTabs } from "./settings-tabs";

import styles from "./settings-page.module.css";

export function SettingsPage({
  household,
  householdSwitcher,
  viewerId,
  onLeave,
  onRefresh,
  onRenameCommitted,
  onNotice,
  onUnsavedChanges,
  activeTab: requestedTab,
  onSelectTab,
}: {
  household: Household;
  householdSwitcher: ReactNode;
  viewerId: string | null;
  onLeave: () => void;
  onRefresh: () => Promise<void>;
  onRenameCommitted?: (name: string) => void;
  onNotice: (message: string, kind?: "success" | "error" | "warning" | "info") => void;
  onUnsavedChanges: (unsaved: boolean) => void;
  activeTab: SettingsTab;
  onSelectTab: (tab: SettingsTab) => void;
}) {
  const viewerMemberId = viewerId ? householdMemberId(viewerId) : null;
  const isOwner = household.members.some(
    (member) => member.id === viewerMemberId && member.role === "OWNER",
  );
  const canSelectTab = (tab: (typeof settingsTabs)[number]) => isOwner || !tab.ownerOnly;
  const activeTab = settingsTabs.some((tab) => tab.id === requestedTab && canSelectTab(tab))
    ? requestedTab
    : defaultSettingsTab;
  const navigation = useSettingsNavigation(activeTab, onSelectTab);
  const changes = useSettingsChangeTracking();
  const mutations = useSettingsMutations({
    household,
    onRefresh,
    onNotice,
    markFormClean: changes.markFormClean,
    setPending: changes.setPending,
  });
  const isPending = changes.isPending;

  const hasUnsavedChanges = changes.hasUnsavedChanges || isPending("settings");

  useEffect(() => {
    onUnsavedChanges(hasUnsavedChanges);
    return () => onUnsavedChanges(false);
  }, [hasUnsavedChanges, onUnsavedChanges]);

  return (
    <Tabs.Root
      value={activeTab}
      onValueChange={(value) => {
        const nextTab = settingsTabs.find((tab) => tab.id === value);
        if (nextTab && canSelectTab(nextTab)) {
          navigation.selectTab(nextTab.id);
        }
      }}
      onChangeCapture={changes.trackFormChange}
    >
      <div className={`page-heading ${styles.settingsHeading}`}>
        <h1>設定</h1>
        {householdSwitcher}
      </div>
      <SettingsTabs isOwner={isOwner} />
      <Tabs.Panel value="accounts" keepMounted className={styles.settingsLayout}>
        {isOwner && (
          <ManagePaymentIdentifiers
            key={household.id}
            household={household}
            hidden={activeTab !== "accounts"}
            onFormClean={changes.markFormClean}
            onPendingChange={(pending) => changes.setPending("payment-identifiers", pending)}
          />
        )}
      </Tabs.Panel>
      <Tabs.Panel value="allocation" keepMounted className={styles.settingsLayout}>
        <ManageDefaultAllocationSection
          key={household.id}
          household={household}
          enabled={activeTab === "allocation"}
          isOwner={isOwner}
          onNotice={onNotice}
          onFormClean={changes.markFormClean}
          onPendingChange={(pending) => changes.setPending("default-allocation", pending)}
        />
      </Tabs.Panel>
      <Tabs.Panel value="catalog" keepMounted className={styles.settingsLayout}>
        <ManageCategoriesSection
          key={household.id}
          householdId={household.id}
          categories={household.categories}
          disabled={isPending("settings")}
          hidden={activeTab !== "catalog"}
          onAdd={mutations.addCategory}
          onArchive={(categoryId, archived) => void mutations.archiveCategory(categoryId, archived)}
          onRename={mutations.renameCategory}
          onCategoryParentSaved={async () => {
            try {
              await onRefresh();
              onNotice("上位カテゴリを保存しました", "success");
            } catch (reason) {
              onNotice(errorMessage(reason), "error");
            }
          }}
          onCategoryParentPending={(pending) => changes.setPending("category-parent", pending)}
          onFormDirty={changes.markFormDirty}
          onFormClean={changes.markFormClean}
        />
      </Tabs.Panel>
      <Tabs.Panel value="merchants" keepMounted className={styles.settingsLayout}>
        {isOwner && (
          <ManageMerchantAliases
            key={household.id}
            householdId={household.id}
            enabled={activeTab === "merchants"}
            onClean={() => changes.markFormClean("merchant-aliases")}
            onPending={(pending) => changes.setPending("merchant-aliases", pending)}
          />
        )}
      </Tabs.Panel>
      <Tabs.Panel value="export" className={styles.settingsLayout}>
        {isOwner && <SettingsExportSection householdId={household.id} />}
      </Tabs.Panel>
      <Tabs.Panel value="delete" className={styles.settingsLayout}>
        {isOwner && (
          <SettingsDeleteSection
            householdId={household.id}
            householdName={household.name}
            onDeleted={onLeave}
          />
        )}
      </Tabs.Panel>
      <Tabs.Panel
        value="members"
        keepMounted
        className={`${styles.settingsLayout} ${styles.membersLayout}`}
      >
        <SettingsMembersSection
          householdId={household.id}
          householdName={household.name}
          members={household.members}
          viewerId={viewerMemberId}
          isOwner={isOwner}
          hidden={activeTab !== "members"}
          disabled={isPending("settings")}
          onRefresh={onRefresh}
          onRenameCommitted={onRenameCommitted}
          onFormClean={changes.markFormClean}
          onPendingChange={(pending) => changes.setPending("household-members", pending)}
          onLeave={onLeave}
          onNotice={onNotice}
        />
        {isOwner && (
          <ManageHouseholdInvitations
            key={household.id}
            householdId={household.id}
            hidden={activeTab !== "members"}
            disabled={isPending("settings") || isPending("invitations")}
            onNotice={onNotice}
            onPendingChange={(pending) => changes.setPending("invitations", pending)}
            onInvitationFormSaved={() => changes.markFormClean("create-invitation")}
          />
        )}
      </Tabs.Panel>
    </Tabs.Root>
  );
}
