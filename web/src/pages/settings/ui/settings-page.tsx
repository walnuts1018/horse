import { Tabs } from "@base-ui/react/tabs";
import { useEffect } from "react";

import { householdMemberId, type Household } from "../../../shared/api";
import { useSettingsAccountBalances } from "../model/account-balances";
import { useAccountSettings } from "../model/account-settings";
import { useAllocationCatalog } from "../model/allocation-catalog";
import { useSettingsChangeTracking } from "../model/settings-change-tracking";
import { useSettingsMutations } from "../model/settings-mutations";
import {
  settingsTabs,
  useSettingsNavigation,
  type SettingsTab,
} from "../model/settings-navigation";
import { ManageAccountActivity } from "./manage-account-activity";
import { ManageAccountSettings } from "./manage-account-settings";
import { ManageAllocationRules, ManageProductCatalog } from "./manage-allocation-catalog";
import { ManageBudgets } from "./manage-budgets";
import { ManageCategoriesSection } from "./manage-categories-section";
import { ManageDefaultAllocationSection } from "./manage-default-allocation-section";
import { ManageFundingSchedules } from "./manage-funding-schedules";
import { ManageHouseholdInvitations } from "./manage-household-invitations";
import { ManagePaymentIdentifiers } from "./manage-payment-identifiers";
import { ManageRecurringExpenses } from "./manage-recurring-expenses";
import { ManageTags } from "./manage-tags";
import { SettingsMembersSection } from "./settings-members-section";
import { SettingsTabs } from "./settings-tabs";
import { ViewAccountBalanceHistory } from "./view-account-balance-history";

import styles from "./settings-page.module.css";

export function SettingsPage({
  household,
  viewerId,
  onLeave,
  onRefresh,
  onRenameCommitted,
  onNotice,
  onUnsavedChanges,
  activeTab,
  onSelectTab,
}: {
  household: Household;
  viewerId: string | null;
  onLeave: () => void;
  onRefresh: () => Promise<void>;
  onRenameCommitted?: (name: string) => void;
  onNotice: (message: string, kind?: "success" | "error" | "warning" | "info") => void;
  onUnsavedChanges: (unsaved: boolean) => void;
  activeTab: SettingsTab;
  onSelectTab: (tab: SettingsTab) => void;
}) {
  const navigation = useSettingsNavigation(activeTab, onSelectTab);
  const viewerMemberId = viewerId ? householdMemberId(viewerId) : null;
  const isOwner = household.members.some(
    (member) => member.id === viewerMemberId && member.role === "OWNER",
  );
  const changes = useSettingsChangeTracking();
  const balances = useSettingsAccountBalances({
    household,
    onNotice,
    enabled: activeTab === "accounts" && household.accounts.length > 0,
  });
  const accountSettings = useAccountSettings({
    household,
    onRefresh,
    onRefreshBalances: balances.refresh,
    onNotice,
    onFormClean: changes.markFormClean,
  });
  const allocationCatalog = useAllocationCatalog({
    household,
    onNotice,
    onFormClean: changes.markFormClean,
    enabled: activeTab === "allocation" || activeTab === "catalog",
  });
  const mutations = useSettingsMutations({
    household,
    onRefresh,
    onNotice,
    markFormClean: changes.markFormClean,
    setPending: changes.setPending,
  });
  const isPending = changes.isPending;

  const overallPending =
    isPending("settings") || accountSettings.pending || allocationCatalog.pending;
  const hasUnsavedChanges = changes.hasUnsavedChanges || overallPending;

  useEffect(() => {
    onUnsavedChanges(hasUnsavedChanges);
    return () => onUnsavedChanges(false);
  }, [hasUnsavedChanges, onUnsavedChanges]);

  return (
    <Tabs.Root
      value={activeTab}
      onValueChange={(value) => {
        const nextTab = settingsTabs.find((tab) => tab.id === value);
        if (nextTab) {
          navigation.selectTab(nextTab.id);
        }
      }}
      onChangeCapture={changes.trackFormChange}
    >
      <div className={`page-heading ${styles.settingsHeading}`}>
        <h1>設定</h1>
      </div>
      <SettingsTabs activeTab={activeTab} />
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
        <ManageAccountSettings
          household={household}
          balances={balances.balances}
          hidden={activeTab !== "accounts"}
          model={accountSettings}
        />
        {household.accounts.length > 0 && (
          <ViewAccountBalanceHistory
            householdId={household.id}
            accounts={household.accounts}
            hidden={activeTab !== "accounts"}
            refreshRevision={balances.historyRevision}
          />
        )}
        {household.accounts.some(({ kind }) => kind !== "CARD") && (
          <ManageAccountActivity
            household={household}
            hidden={activeTab !== "accounts"}
            onNotice={onNotice}
            onFormClean={changes.markFormClean}
            onPendingChange={(pending) => changes.setPending("account-activity", pending)}
            onRecorded={balances.refreshAfterActivity}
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
        <ManageAllocationRules household={household} model={allocationCatalog} />
      </Tabs.Panel>
      <Tabs.Panel value="catalog" keepMounted className={styles.settingsLayout}>
        <ManageCategoriesSection
          categories={household.categories}
          categoryName={mutations.categoryName}
          disabled={isPending("settings")}
          hidden={activeTab !== "catalog"}
          onCategoryNameChange={mutations.setCategoryName}
          onAdd={mutations.addCategory}
          onArchive={(categoryId, archived) => void mutations.archiveCategory(categoryId, archived)}
          onRename={mutations.renameCategory}
          onFormDirty={changes.markFormDirty}
          onFormClean={changes.markFormClean}
        />
        <ManageProductCatalog household={household} model={allocationCatalog} />
        <ManageTags
          householdId={household.id}
          hidden={activeTab !== "catalog"}
          onNotice={onNotice}
          onFormDirty={changes.markFormDirty}
          onFormClean={changes.markFormClean}
          onPendingChange={(pending) => changes.setPending("tags", pending)}
        />
      </Tabs.Panel>
      <Tabs.Panel value="planning" keepMounted className={styles.settingsLayout}>
        <ManageBudgets
          householdId={household.id}
          categories={household.categories}
          hidden={activeTab !== "planning"}
          onNotice={onNotice}
          onFormDirty={changes.markFormDirty}
          onFormClean={changes.markFormClean}
          onPendingChange={(pending) => changes.setPending("budgets", pending)}
        />
        <ManageRecurringExpenses
          householdId={household.id}
          categories={household.categories}
          accounts={household.accounts}
          hidden={activeTab !== "planning"}
          onNotice={onNotice}
          onFormDirty={changes.markFormDirty}
          onFormClean={changes.markFormClean}
          onPendingChange={(pending) => changes.setPending("recurring-expenses", pending)}
        />
        <ManageFundingSchedules
          household={household}
          hidden={activeTab !== "planning"}
          onNotice={onNotice}
          onFormDirty={changes.markFormDirty}
          onFormClean={changes.markFormClean}
          onPendingChange={(pending) => changes.setPending("funding-schedule", pending)}
        />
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
