import styles from "./Backdrop.module.css";

interface BackdropProps {
  readonly hidden?: boolean;
}

export function Backdrop({ hidden = false }: BackdropProps) {
  return (
    <div className={styles.backdrop} aria-hidden="true" hidden={hidden}>
      <div className={styles.ember} />
      <div className={styles.arcane} />
      <div className={styles.gold} />
      <div className={styles.noise} />
    </div>
  );
}
