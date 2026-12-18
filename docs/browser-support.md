# ブラウザー対応

## 対象ブラウザー

フロントエンドのCSS、JavaScript、Web APIは[web/.browserslistrc](../web/.browserslistrc)に記載したブラウザーを対象にします。対象はデスクトップ版Chrome・Edge・Firefox・Safari、Android版Chrome、iOS Safariの各直近2バージョンです。AGRと同じBrowserslistの条件を使います。

## 対応方法

対象ブラウザーで利用できないCSS機能やWeb APIを使う場合は、実行時に機能を検出して代替手段へ切り替える段階的拡張にします。機能検出も代替手段も用意できない機能は使用しません。

oxlintの`compat/compat`とStylelintの`plugin/browser-compat`はBrowserslistの対象を参照し、JavaScript APIとCSS機能の互換性を検査します。例外は個別のlint設定で対象を絞って許可します。

## ホーム画面からの利用

対応ブラウザーではホーム画面から起動できます。オフラインで開けるのは、端末に保存済みの購入下書きです。帳簿・精算・証憑はネットワーク接続が必要で、Service WorkerのCache Storageには保存しません。端末でアカウントや対象の家計簿が変わった場合は、開いていた下書きを閉じます。
