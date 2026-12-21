import { Drawer, type DrawerPopupProps } from "@base-ui/react/drawer";

import styles from "./edit-surface.module.css";

function Popup({
  children,
  className,
  ...props
}: Omit<DrawerPopupProps, "className"> & {
  className?: string;
}) {
  return (
    <Drawer.VirtualKeyboardProvider>
      <Drawer.Viewport className={styles.viewport}>
        <Drawer.Popup className={`dialog-popup ${className ?? ""} ${styles.popup}`} {...props}>
          <div className={styles.handle} aria-hidden="true" />
          <Drawer.Content className={styles.content} data-base-ui-swipe-ignore>
            {children}
          </Drawer.Content>
        </Drawer.Popup>
      </Drawer.Viewport>
    </Drawer.VirtualKeyboardProvider>
  );
}

export const EditSurface = {
  Root: Drawer.Root,
  Trigger: Drawer.Trigger,
  Portal: Drawer.Portal,
  Backdrop: Drawer.Backdrop,
  Popup,
  Title: Drawer.Title,
  Close: Drawer.Close,
};
