/* Profile library: interface texts in the 8 languages + the interface itself ("Library" panel, "Share" button
   and suggestion notice). It lives in a separate file, loaded LAST in index.html (after the main script, from
   which it uses h, call, toast, invoke…), so it does not mix with the rest of the interface. The texts of the
   ENTRIES (name, description, notes, tags) come from profiles/*.json and are in English: they are data.
   Claves nuevas: prefijo «lib.» (ver ui/I18N.md). */
I18N.add('es', {
  'lib.btn': 'Biblioteca',
  'lib.title': 'Biblioteca de perfiles',
  'lib.hint': 'Perfiles listos para añadir de un clic, incluidos en Cloakpad (sin conexión). Su texto está en inglés. «Sin probar» significa que nadie lo ha comprobado todavía: tómalo como punto de partida.',
  'lib.search.ph': 'Buscar por juego, proceso o etiqueta',
  'lib.tag.all': 'Todas',
  'lib.count.one': '{n} perfil',
  'lib.count.other': '{n} perfiles',
  'lib.empty': 'Nada coincide con la búsqueda.',
  'lib.badge.verified': 'Verificado',
  'lib.badge.untested': 'Sin probar',
  'lib.badge.generic': 'Plantilla',
  'lib.badge.direct': 'Mando directo',
  'lib.have': 'Ya tienes un perfil para este juego',
  'lib.match': 'Procesos: {list}',
  'lib.generic.hint': 'Plantilla genérica: eliges el proceso al añadirla.',
  'lib.add': 'Añadir',
  'lib.exe.ph': 'p. ej. eldenring.exe',
  'lib.exe.go': 'Añadir',
  'lib.exe.cancel': 'Cancelar',
  'lib.done': '«{name}» añadido a tus perfiles.',
  'lib.replaced': 'Perfil «{name}» sustituido por el de la biblioteca.',
  'lib.conflict': 'Ya tienes un perfil para {exe} («{profile}»). ¿Sustituir sus ajustes por los de la biblioteca?',
  'lib.conflict.replace': 'Sustituir',
  'lib.conflict.keep': 'Mantener el mío',
  'lib.badexe': '«{exe}» no es un nombre de proceso válido.',
  'lib.pref': 'Avisarme cuando haya un perfil para un juego abierto',
  'lib.close': 'Cerrar',
  'lib.sugg.text': 'Hay un perfil para {name}',
  'lib.sugg.add': 'Añadir',
  'lib.sugg.later': 'Ahora no',
  'lib.sugg.never': 'No volver a preguntar',
  'lib.share': 'Compartir',
  'lib.share.tip': 'Exportar este perfil para pasarlo a otra persona o proponerlo a la biblioteca',
  'lib.share.title': 'Compartir «{name}»',
  'lib.share.nolib': 'Este perfil usa los ajustes globales, así que no hay nada propio que compartir con la biblioteca. Cambia algún ajuste del perfil primero.',
  'lib.share.copy': 'Copiar',
  'lib.share.copied': 'Copiado.',
  'lib.share.copyfail': 'No se pudo copiar: selecciona el texto y cópialo a mano.',
});
I18N.add('en', {
  'lib.btn': 'Library',
  'lib.title': 'Profile library',
  'lib.hint': 'Ready-made profiles you can add in one click, bundled with Cloakpad (works offline). Their text is in English. “Untested” means nobody has checked it yet: treat it as a starting point.',
  'lib.search.ph': 'Search by game, process or tag',
  'lib.tag.all': 'All',
  'lib.count.one': '{n} profile',
  'lib.count.other': '{n} profiles',
  'lib.empty': 'Nothing matches your search.',
  'lib.badge.verified': 'Verified',
  'lib.badge.untested': 'Untested',
  'lib.badge.generic': 'Template',
  'lib.badge.direct': 'Direct controller',
  'lib.have': 'You already have a profile for this game',
  'lib.match': 'Processes: {list}',
  'lib.generic.hint': 'Generic template: you pick the process when adding it.',
  'lib.add': 'Add',
  'lib.exe.ph': 'e.g. eldenring.exe',
  'lib.exe.go': 'Add',
  'lib.exe.cancel': 'Cancel',
  'lib.done': '“{name}” added to your profiles.',
  'lib.replaced': 'Profile “{name}” replaced with the library one.',
  'lib.conflict': 'You already have a profile for {exe} (“{profile}”). Replace its settings with the library ones?',
  'lib.conflict.replace': 'Replace',
  'lib.conflict.keep': 'Keep mine',
  'lib.badexe': '“{exe}” is not a valid process name.',
  'lib.pref': 'Tell me when there is a profile for a game that is open',
  'lib.close': 'Close',
  'lib.sugg.text': 'There is a profile for {name}',
  'lib.sugg.add': 'Add',
  'lib.sugg.later': 'Not now',
  'lib.sugg.never': 'Don’t ask again',
  'lib.share': 'Share',
  'lib.share.tip': 'Export this profile to pass it on or propose it to the library',
  'lib.share.title': 'Share “{name}”',
  'lib.share.nolib': 'This profile uses the global settings, so there is nothing of its own to share with the library. Change a setting of the profile first.',
  'lib.share.copy': 'Copy',
  'lib.share.copied': 'Copied.',
  'lib.share.copyfail': 'Could not copy: select the text and copy it by hand.',
});
I18N.add('pt', {
  'lib.btn': 'Biblioteca',
  'lib.title': 'Biblioteca de perfis',
  'lib.hint': 'Perfis prontos para adicionar com um clique, incluídos no Cloakpad (funciona offline). O texto deles está em inglês. “Não testado” significa que ninguém conferiu ainda: use como ponto de partida.',
  'lib.search.ph': 'Buscar por jogo, processo ou etiqueta',
  'lib.tag.all': 'Todas',
  'lib.count.one': '{n} perfil',
  'lib.count.other': '{n} perfis',
  'lib.empty': 'Nada corresponde à busca.',
  'lib.badge.verified': 'Verificado',
  'lib.badge.untested': 'Não testado',
  'lib.badge.generic': 'Modelo',
  'lib.badge.direct': 'Controle direto',
  'lib.have': 'Você já tem um perfil para este jogo',
  'lib.match': 'Processos: {list}',
  'lib.generic.hint': 'Modelo genérico: você escolhe o processo ao adicioná-lo.',
  'lib.add': 'Adicionar',
  'lib.exe.ph': 'ex.: eldenring.exe',
  'lib.exe.go': 'Adicionar',
  'lib.exe.cancel': 'Cancelar',
  'lib.done': '“{name}” adicionado aos seus perfis.',
  'lib.replaced': 'Perfil “{name}” substituído pelo da biblioteca.',
  'lib.conflict': 'Você já tem um perfil para {exe} (“{profile}”). Substituir as configurações dele pelas da biblioteca?',
  'lib.conflict.replace': 'Substituir',
  'lib.conflict.keep': 'Manter o meu',
  'lib.badexe': '“{exe}” não é um nome de processo válido.',
  'lib.pref': 'Avisar quando houver um perfil para um jogo aberto',
  'lib.close': 'Fechar',
  'lib.sugg.text': 'Há um perfil para {name}',
  'lib.sugg.add': 'Adicionar',
  'lib.sugg.later': 'Agora não',
  'lib.sugg.never': 'Não perguntar de novo',
  'lib.share': 'Compartilhar',
  'lib.share.tip': 'Exportar este perfil para passar adiante ou propor à biblioteca',
  'lib.share.title': 'Compartilhar “{name}”',
  'lib.share.nolib': 'Este perfil usa as configurações globais, então não há nada próprio para compartilhar com a biblioteca. Mude alguma configuração do perfil primeiro.',
  'lib.share.copy': 'Copiar',
  'lib.share.copied': 'Copiado.',
  'lib.share.copyfail': 'Não foi possível copiar: selecione o texto e copie manualmente.',
});
I18N.add('fr', {
  'lib.btn': 'Bibliothèque',
  'lib.title': 'Bibliothèque de profils',
  'lib.hint': 'Des profils prêts à ajouter en un clic, inclus dans Cloakpad (fonctionne hors ligne). Leur texte est en anglais. « Non testé » signifie que personne ne l’a encore vérifié : prenez-le comme point de départ.',
  'lib.search.ph': 'Rechercher par jeu, processus ou étiquette',
  'lib.tag.all': 'Toutes',
  'lib.count.one': '{n} profil',
  'lib.count.other': '{n} profils',
  'lib.empty': 'Aucun résultat pour cette recherche.',
  'lib.badge.verified': 'Vérifié',
  'lib.badge.untested': 'Non testé',
  'lib.badge.generic': 'Modèle',
  'lib.badge.direct': 'Manette directe',
  'lib.have': 'Vous avez déjà un profil pour ce jeu',
  'lib.match': 'Processus : {list}',
  'lib.generic.hint': 'Modèle générique : vous choisissez le processus à l’ajout.',
  'lib.add': 'Ajouter',
  'lib.exe.ph': 'ex. eldenring.exe',
  'lib.exe.go': 'Ajouter',
  'lib.exe.cancel': 'Annuler',
  'lib.done': '« {name} » ajouté à vos profils.',
  'lib.replaced': 'Profil « {name} » remplacé par celui de la bibliothèque.',
  'lib.conflict': 'Vous avez déjà un profil pour {exe} (« {profile} »). Remplacer ses réglages par ceux de la bibliothèque ?',
  'lib.conflict.replace': 'Remplacer',
  'lib.conflict.keep': 'Garder le mien',
  'lib.badexe': '« {exe} » n’est pas un nom de processus valide.',
  'lib.pref': 'Me prévenir quand un profil existe pour un jeu ouvert',
  'lib.close': 'Fermer',
  'lib.sugg.text': 'Il existe un profil pour {name}',
  'lib.sugg.add': 'Ajouter',
  'lib.sugg.later': 'Pas maintenant',
  'lib.sugg.never': 'Ne plus demander',
  'lib.share': 'Partager',
  'lib.share.tip': 'Exporter ce profil pour le transmettre ou le proposer à la bibliothèque',
  'lib.share.title': 'Partager « {name} »',
  'lib.share.nolib': 'Ce profil utilise les réglages globaux : il n’y a rien de propre à partager avec la bibliothèque. Modifiez d’abord un réglage du profil.',
  'lib.share.copy': 'Copier',
  'lib.share.copied': 'Copié.',
  'lib.share.copyfail': 'Copie impossible : sélectionnez le texte et copiez-le à la main.',
});
I18N.add('de', {
  'lib.btn': 'Bibliothek',
  'lib.title': 'Profilbibliothek',
  'lib.hint': 'Fertige Profile zum Hinzufügen mit einem Klick, in Cloakpad enthalten (funktioniert offline). Ihre Texte sind auf Englisch. „Ungetestet“ heißt: Noch hat es niemand geprüft, nimm es als Ausgangspunkt.',
  'lib.search.ph': 'Nach Spiel, Prozess oder Tag suchen',
  'lib.tag.all': 'Alle',
  'lib.count.one': '{n} Profil',
  'lib.count.other': '{n} Profile',
  'lib.empty': 'Nichts passt zur Suche.',
  'lib.badge.verified': 'Geprüft',
  'lib.badge.untested': 'Ungetestet',
  'lib.badge.generic': 'Vorlage',
  'lib.badge.direct': 'Direkter Controller',
  'lib.have': 'Du hast schon ein Profil für dieses Spiel',
  'lib.match': 'Prozesse: {list}',
  'lib.generic.hint': 'Allgemeine Vorlage: Den Prozess wählst du beim Hinzufügen.',
  'lib.add': 'Hinzufügen',
  'lib.exe.ph': 'z. B. eldenring.exe',
  'lib.exe.go': 'Hinzufügen',
  'lib.exe.cancel': 'Abbrechen',
  'lib.done': '„{name}“ zu deinen Profilen hinzugefügt.',
  'lib.replaced': 'Profil „{name}“ durch das aus der Bibliothek ersetzt.',
  'lib.conflict': 'Du hast schon ein Profil für {exe} („{profile}“). Seine Einstellungen durch die der Bibliothek ersetzen?',
  'lib.conflict.replace': 'Ersetzen',
  'lib.conflict.keep': 'Meins behalten',
  'lib.badexe': '„{exe}“ ist kein gültiger Prozessname.',
  'lib.pref': 'Hinweisen, wenn es ein Profil für ein geöffnetes Spiel gibt',
  'lib.close': 'Schließen',
  'lib.sugg.text': 'Es gibt ein Profil für {name}',
  'lib.sugg.add': 'Hinzufügen',
  'lib.sugg.later': 'Jetzt nicht',
  'lib.sugg.never': 'Nicht mehr fragen',
  'lib.share': 'Teilen',
  'lib.share.tip': 'Dieses Profil exportieren, um es weiterzugeben oder der Bibliothek vorzuschlagen',
  'lib.share.title': '„{name}“ teilen',
  'lib.share.nolib': 'Dieses Profil nutzt die globalen Einstellungen, also gibt es nichts Eigenes für die Bibliothek. Ändere zuerst eine Einstellung des Profils.',
  'lib.share.copy': 'Kopieren',
  'lib.share.copied': 'Kopiert.',
  'lib.share.copyfail': 'Kopieren nicht möglich: Text markieren und von Hand kopieren.',
});
I18N.add('it', {
  'lib.btn': 'Libreria',
  'lib.title': 'Libreria di profili',
  'lib.hint': 'Profili pronti da aggiungere con un clic, inclusi in Cloakpad (funziona offline). Il loro testo è in inglese. “Non testato” significa che nessuno l’ha ancora verificato: usalo come punto di partenza.',
  'lib.search.ph': 'Cerca per gioco, processo o etichetta',
  'lib.tag.all': 'Tutte',
  'lib.count.one': '{n} profilo',
  'lib.count.other': '{n} profili',
  'lib.empty': 'Nessun risultato per la ricerca.',
  'lib.badge.verified': 'Verificato',
  'lib.badge.untested': 'Non testato',
  'lib.badge.generic': 'Modello',
  'lib.badge.direct': 'Controller diretto',
  'lib.have': 'Hai già un profilo per questo gioco',
  'lib.match': 'Processi: {list}',
  'lib.generic.hint': 'Modello generico: scegli il processo quando lo aggiungi.',
  'lib.add': 'Aggiungi',
  'lib.exe.ph': 'es. eldenring.exe',
  'lib.exe.go': 'Aggiungi',
  'lib.exe.cancel': 'Annulla',
  'lib.done': '“{name}” aggiunto ai tuoi profili.',
  'lib.replaced': 'Profilo “{name}” sostituito con quello della libreria.',
  'lib.conflict': 'Hai già un profilo per {exe} (“{profile}”). Sostituire le sue impostazioni con quelle della libreria?',
  'lib.conflict.replace': 'Sostituisci',
  'lib.conflict.keep': 'Tieni il mio',
  'lib.badexe': '“{exe}” non è un nome di processo valido.',
  'lib.pref': 'Avvisami quando c’è un profilo per un gioco aperto',
  'lib.close': 'Chiudi',
  'lib.sugg.text': 'C’è un profilo per {name}',
  'lib.sugg.add': 'Aggiungi',
  'lib.sugg.later': 'Non ora',
  'lib.sugg.never': 'Non chiedere più',
  'lib.share': 'Condividi',
  'lib.share.tip': 'Esporta questo profilo per passarlo a qualcuno o proporlo alla libreria',
  'lib.share.title': 'Condividi “{name}”',
  'lib.share.nolib': 'Questo profilo usa le impostazioni globali, quindi non c’è nulla di proprio da condividere con la libreria. Cambia prima un’impostazione del profilo.',
  'lib.share.copy': 'Copia',
  'lib.share.copied': 'Copiato.',
  'lib.share.copyfail': 'Impossibile copiare: seleziona il testo e copialo a mano.',
});
I18N.add('ja', {
  'lib.btn': 'ライブラリ',
  'lib.title': 'プロファイルライブラリ',
  'lib.hint': 'ワンクリックで追加できる既成のプロファイルです。Cloakpad に同梱されており、オフラインで使えます。説明文は英語です。「未検証」はまだ誰も確認していないという意味で、出発点として使ってください。',
  'lib.search.ph': 'ゲーム、プロセス、タグで検索',
  'lib.tag.all': 'すべて',
  'lib.count.other': '{n} 件のプロファイル',
  'lib.empty': '検索に一致するものはありません。',
  'lib.badge.verified': '検証済み',
  'lib.badge.untested': '未検証',
  'lib.badge.generic': 'テンプレート',
  'lib.badge.direct': 'コントローラー直結',
  'lib.have': 'このゲームのプロファイルは既にあります',
  'lib.match': 'プロセス: {list}',
  'lib.generic.hint': '汎用テンプレートです。追加するときにプロセスを選びます。',
  'lib.add': '追加',
  'lib.exe.ph': '例: eldenring.exe',
  'lib.exe.go': '追加',
  'lib.exe.cancel': 'キャンセル',
  'lib.done': '「{name}」をプロファイルに追加しました。',
  'lib.replaced': 'プロファイル「{name}」をライブラリのものに置き換えました。',
  'lib.conflict': '{exe} のプロファイル(「{profile}」)は既にあります。設定をライブラリのものに置き換えますか?',
  'lib.conflict.replace': '置き換える',
  'lib.conflict.keep': '自分のものを残す',
  'lib.badexe': '「{exe}」は有効なプロセス名ではありません。',
  'lib.pref': '起動中のゲームにプロファイルがあるときに知らせる',
  'lib.close': '閉じる',
  'lib.sugg.text': '{name} のプロファイルがあります',
  'lib.sugg.add': '追加',
  'lib.sugg.later': '今はしない',
  'lib.sugg.never': '今後は表示しない',
  'lib.share': '共有',
  'lib.share.tip': 'このプロファイルを書き出して、渡したりライブラリに提案したりします',
  'lib.share.title': '「{name}」を共有',
  'lib.share.nolib': 'このプロファイルは共通設定を使っているため、ライブラリに共有できる独自の内容がありません。先にプロファイルの設定を変更してください。',
  'lib.share.copy': 'コピー',
  'lib.share.copied': 'コピーしました。',
  'lib.share.copyfail': 'コピーできませんでした。テキストを選択して手動でコピーしてください。',
});
I18N.add('zh-Hans', {
  'lib.btn': '配置文件库',
  'lib.title': '配置文件库',
  'lib.hint': '可一键添加的现成配置,已内置在 Cloakpad 中(离线可用)。条目文字为英文。“未测试”表示还没有人验证过,请当作起点使用。',
  'lib.search.ph': '按游戏、进程或标签搜索',
  'lib.tag.all': '全部',
  'lib.count.other': '{n} 个配置',
  'lib.empty': '没有符合搜索的内容。',
  'lib.badge.verified': '已验证',
  'lib.badge.untested': '未测试',
  'lib.badge.generic': '模板',
  'lib.badge.direct': '直接使用手柄',
  'lib.have': '你已经有这个游戏的配置了',
  'lib.match': '进程:{list}',
  'lib.generic.hint': '通用模板:添加时由你选择进程。',
  'lib.add': '添加',
  'lib.exe.ph': '例如 eldenring.exe',
  'lib.exe.go': '添加',
  'lib.exe.cancel': '取消',
  'lib.done': '已将“{name}”添加到你的配置。',
  'lib.replaced': '配置“{name}”已替换为配置库中的版本。',
  'lib.conflict': '你已经有 {exe} 的配置(“{profile}”)。要用配置库的设置替换它吗?',
  'lib.conflict.replace': '替换',
  'lib.conflict.keep': '保留我的',
  'lib.badexe': '“{exe}”不是有效的进程名。',
  'lib.pref': '有已打开游戏的配置时提醒我',
  'lib.close': '关闭',
  'lib.sugg.text': '有适用于 {name} 的配置',
  'lib.sugg.add': '添加',
  'lib.sugg.later': '暂不',
  'lib.sugg.never': '不再询问',
  'lib.share': '分享',
  'lib.share.tip': '导出此配置,转给他人或提交到配置库',
  'lib.share.title': '分享“{name}”',
  'lib.share.nolib': '此配置使用全局设置,没有可分享给配置库的独有内容。请先修改该配置的某项设置。',
  'lib.share.copy': '复制',
  'lib.share.copied': '已复制。',
  'lib.share.copyfail': '无法复制:请选中文本后手动复制。',
});

/* ───────────── interfaz ───────────── */
(() => {
  const css = `
  .libbtn { margin-left: 8px; }
  .libpanel { margin-top: 12px; padding: 12px; border-radius: 14px; border: 1px solid var(--line); background: var(--glass); }
  .libpanel[hidden], .libshare[hidden], #libsuggest[hidden] { display: none; }
  .libhead { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  .libhead h4 { margin: 0; font-size: 14px; }
  .libhead .x, .libshare .x { border: 0; background: transparent; color: var(--dim); cursor: pointer; font-size: 16px; width: 26px; height: 26px; border-radius: 8px; }
  .libhead .x:hover, .libshare .x:hover { color: var(--ink); background: rgba(255,255,255,.08); }
  .libpanel input[type=search], .libshare input[type=text], .libcard input[type=text] { width: 100%; box-sizing: border-box; background: rgba(255,255,255,.05); border: 1px solid var(--line); color: var(--ink); font: 13px "Inter", "Segoe UI", sans-serif; padding: 7px 10px; border-radius: 10px; outline: none; -webkit-user-select: text; user-select: text; }
  .libpanel input:focus-visible, .libcard input:focus-visible { box-shadow: 0 0 0 2px var(--v); }
  .libtags { display: flex; flex-wrap: wrap; gap: 5px; margin: 10px 0 4px; }
  .libtags button { font: 500 11.5px "Inter", "Segoe UI", sans-serif; padding: 3px 9px; border-radius: 99px; border: 1px solid var(--line); background: rgba(255,255,255,.02); color: var(--dim); cursor: pointer; }
  .libtags button:hover { color: var(--ink); }
  .libtags button.on { color: var(--ink); border-color: rgba(139,123,255,.6); background: rgba(139,123,255,.18); }
  .libcount { font-size: 11.5px; color: var(--dim); margin: 6px 0; }
  .liblist { max-height: 340px; overflow-y: auto; padding-right: 2px; color-scheme: dark; }
  .libcard { padding: 10px 12px; margin-bottom: 8px; border-radius: 12px; border: 1px solid var(--line); background: rgba(255,255,255,.025); }
  .libcard .top { display: flex; align-items: flex-start; gap: 10px; }
  .libcard .nm { flex: 1; min-width: 0; font-weight: 600; font-size: 13.5px; overflow-wrap: anywhere; }
  .libcard .badges { display: flex; flex-wrap: wrap; gap: 5px; margin-top: 4px; }
  .badge2 { font: 600 10.5px "Inter", "Segoe UI", sans-serif; padding: 2px 8px; border-radius: 99px; border: 1px solid var(--line); color: var(--dim); }
  .badge2.ok { color: var(--c); border-color: rgba(77,225,200,.5); background: rgba(77,225,200,.1); }
  .badge2.warn { color: var(--warn); border-color: rgba(255,198,92,.45); background: rgba(255,198,92,.08); }
  .badge2.info { color: #9fd0ff; border-color: rgba(120,200,255,.4); background: rgba(120,200,255,.08); }
  .libcard p { margin: 8px 0 0; font-size: 12.5px; line-height: 1.45; color: var(--ink); overflow-wrap: anywhere; }
  .libcard .meta { margin-top: 6px; font-size: 11.5px; color: var(--dim); overflow-wrap: anywhere; }
  .libcard .meta code, .libcard .tg { font: 11px ui-monospace, "Cascadia Mono", Consolas, monospace; }
  .libcard .tg { display: inline-block; margin: 6px 5px 0 0; padding: 1px 7px; border-radius: 6px; background: rgba(255,255,255,.05); color: var(--dim); }
  .libcard .ask { display: flex; gap: 8px; margin-top: 10px; flex-wrap: wrap; }
  .libcard .ask input { flex: 1; min-width: 180px; }
  .libcard .conf { margin-top: 10px; padding: 8px 10px; border-radius: 10px; border: 1px solid rgba(255,198,92,.4); background: rgba(255,198,92,.07); font-size: 12.5px; }
  .libcard .conf .row { display: flex; gap: 8px; margin-top: 8px; }
  .libfoot { margin-top: 8px; display: flex; align-items: center; gap: 8px; font-size: 12.5px; color: var(--dim); }
  .libshare { margin: 10px 0 12px; padding: 12px; border-radius: 14px; border: 1px solid var(--line); background: var(--glass); }
  .libshare .tabs2 { display: flex; gap: 6px; margin: 10px 0 8px; }
  .libshare .tabs2 button { font: 600 12px "Inter", "Segoe UI", sans-serif; padding: 5px 10px; border-radius: 8px; border: 1px solid var(--line); background: transparent; color: var(--dim); cursor: pointer; }
  .libshare .tabs2 button.on { color: var(--ink); background: rgba(255,255,255,.1); }
  .libshare textarea.tx { color-scheme: dark; }
  .libshare .acts { display: flex; gap: 8px; margin-top: 8px; align-items: center; flex-wrap: wrap; }
  .libshare .msg { font-size: 12px; color: var(--muted); display: block; margin-top: 6px; }
  .libshare .shrwhat { font: 600 12px "Inter", "Segoe UI", sans-serif; color: var(--dim); margin: 10px 0 4px; }
  .libshare .shrfields { display: grid; grid-template-columns: max-content 1fr; gap: 3px 12px; margin: 0; font-size: 12.5px; }
  .libshare .shrfields dt { color: var(--dim); } .libshare .shrfields dd { margin: 0; overflow-wrap: anywhere; }
  .libshare .tx { min-height: 120px; }
  .profile.hasshare { grid-template-columns: 1fr auto auto auto auto; }
  #libsuggest { position: absolute; left: 50%; top: 52px; transform: translateX(-50%); z-index: 60; width: min(560px, 92%); box-sizing: border-box; padding: 10px 14px; border-radius: 14px;
    background: #141622; border: 1px solid rgba(139,123,255,.45); box-shadow: 0 10px 40px rgba(0,0,0,.5); display: flex; align-items: center; gap: 10px; flex-wrap: wrap; font-size: 13px; }
  #libsuggest .tx { flex: 1; min-width: 180px; overflow-wrap: anywhere; }
  #libsuggest .tx small { display: block; color: var(--dim); font-size: 11.5px; }
  #libsuggest .btns { display: flex; gap: 6px; flex-wrap: wrap; }
  `;
  document.head.append(Object.assign(document.createElement('style'), { textContent: css }));

  const state = { entries: [], q: '', tag: '', asking: null, conflict: null, scroll: 0, sharing: null, loaded: false };
  const later = new Set(); // "Not now": only until the application is closed
  const E = (id) => document.getElementById(id);

  // ── panel «Biblioteca» ──
  const addBtn = E('addgame');
  const libBtn = h('button', { class: 'btn libbtn', id: 'libbtn' });
  addBtn.after(libBtn);
  const panel = h('div', { class: 'libpanel', id: 'libpanel', hidden: '' });
  E('picker').after(panel);
  const shareBox = h('div', { class: 'libshare', id: 'libshare', hidden: '' });
  E('profiles').after(shareBox);

  const entryMatches = (e) => {
    const q = state.q.trim().toLowerCase();
    if (state.tag && !(e.tags || []).includes(state.tag)) return false;
    if (!q) return true;
    return [e.name, e.description, ...(e.match || []), ...(e.tags || [])].some((s) => String(s).toLowerCase().includes(q));
  };

  function card(e) {
    const badges = h('div', { class: 'badges' },
      h('span', { class: 'badge2 ' + (e.verified ? 'ok' : 'warn') }, t(e.verified ? 'lib.badge.verified' : 'lib.badge.untested')));
    if (e.template) badges.append(h('span', { class: 'badge2' }, t('lib.badge.generic')));
    if (e.passthrough) badges.append(h('span', { class: 'badge2 info' }, t('lib.badge.direct')));
    if (e.added) badges.append(h('span', { class: 'badge2' }, t('lib.have')));
    const add = h('button', { class: 'btn sm' }, t('lib.add'));
    add.onclick = () => { if (e.template) { state.asking = e.id; state.conflict = null; renderPanel(); } else doImport(e, null, false); };
    const c = h('div', { class: 'libcard' }, h('div', { class: 'top' }, h('div', { class: 'nm' }, e.name, badges), add), h('p', {}, e.description));
    c.append(h('div', { class: 'meta' }, e.template ? t('lib.generic.hint') : t('lib.match', { list: e.match.join(', ') })));
    c.append(h('div', { class: 'meta' }, e.notes));
    for (const tg of e.tags || []) c.append(h('span', { class: 'tg' }, tg));
    if (state.asking === e.id) {
      const inp = h('input', { type: 'text', placeholder: t('lib.exe.ph'), spellcheck: 'false', 'aria-label': t('lib.exe.ph') });
      const go = h('button', { class: 'btn sm primary' }, t('lib.exe.go'));
      const cancel = h('button', { class: 'btn sm' }, t('lib.exe.cancel'));
      const run = () => { const v = inp.value.trim(); if (v) doImport(e, [v], false); };
      go.onclick = run; inp.onkeydown = (ev) => { if (ev.key === 'Enter') run(); };
      cancel.onclick = () => { state.asking = null; renderPanel(); };
      c.append(h('div', { class: 'ask' }, inp, go, cancel));
      setTimeout(() => inp.focus(), 0);
    }
    if (state.conflict && state.conflict.id === e.id) {
      const cf = state.conflict;
      const rep = h('button', { class: 'btn sm danger' }, t('lib.conflict.replace'));
      const keep = h('button', { class: 'btn sm' }, t('lib.conflict.keep'));
      rep.onclick = () => doImport(e, cf.exes, true);
      keep.onclick = () => { state.conflict = null; renderPanel(); };
      c.append(h('div', { class: 'conf' }, t('lib.conflict', { exe: cf.list.map((x) => x.exe).join(', '), profile: cf.list.map((x) => x.profile_name).join(', ') }), h('div', { class: 'row' }, rep, keep)));
    }
    return c;
  }

  function renderPanel() {
    if (panel.hidden) return;
    const keep = panel.querySelector('input[type=search]');
    const oldList = E('liblist'); if (oldList) state.scroll = oldList.scrollTop;
    const hadFocus = keep && document.activeElement === keep;
    panel.textContent = '';
    const close = h('button', { class: 'x', title: t('lib.close'), 'aria-label': t('lib.close') }, '✕');
    close.onclick = () => { panel.hidden = true; };
    panel.append(h('div', { class: 'libhead' }, h('h4', {}, t('lib.title')), close), h('p', { class: 'hint', style: 'margin:6px 0 10px' }, t('lib.hint')));
    const search = h('input', { type: 'search', placeholder: t('lib.search.ph'), 'aria-label': t('lib.search.ph'), spellcheck: 'false' });
    search.value = state.q;
    search.oninput = () => { state.q = search.value; renderList(); };
    panel.append(search);
    const tags = [...new Set(state.entries.flatMap((e) => e.tags || []))].sort();
    const bar = h('div', { class: 'libtags' });
    for (const tg of ['', ...tags]) {
      const b = h('button', { class: state.tag === tg ? 'on' : '' }, tg || t('lib.tag.all'));
      b.onclick = () => { state.tag = tg; renderPanel(); };
      bar.append(b);
    }
    panel.append(bar, h('div', { class: 'libcount', id: 'libcount' }), h('div', { class: 'liblist', id: 'liblist' }));
    const sw = h('input', { type: 'checkbox', class: 'sw', id: 'lib-pref' });
    sw.checked = !(last && last.settings && last.settings.library_suggestions === false);
    sw.onchange = () => call('library_pref', { ignore: null, suggestions: sw.checked });
    panel.append(h('label', { class: 'libfoot' }, sw, t('lib.pref')));
    renderList();
    if (hadFocus) search.focus();
  }
  function renderList() {
    const list = E('liblist'); if (!list) return;
    const top = state.scroll || list.scrollTop; state.scroll = 0;
    list.textContent = '';
    const shown = state.entries.filter(entryMatches);
    E('libcount').textContent = t('lib.count', { n: shown.length });
    if (!shown.length) list.append(h('div', { class: 'empty' }, t('lib.empty')));
    for (const e of shown) list.append(card(e));
    list.scrollTop = top;
  }

  async function refresh() {
    try { state.entries = await invoke('library_list'); state.loaded = true; } catch (e) { say(e); }
    renderPanel();
  }
  async function doImport(e, exes, replace) {
    try {
      const r = await invoke('library_import', { id: e.id, exes, replace });
      if (r.status === 'done') {
        state.asking = null; state.conflict = null;
        toast(t(r.replaced ? 'lib.replaced' : 'lib.done', { name: e.name }), 'done');
        setTimeout(refresh, 250);
      } else if (r.status === 'conflicts') {
        state.conflict = { id: e.id, exes, list: r.conflicts }; renderPanel();
      } else if (r.status === 'bad_exe') {
        toast(t('lib.badexe', { exe: r.bad }), 'warn');
      } else if (r.status === 'needs_exe') {
        state.asking = e.id; renderPanel();
      }
    } catch (err) { say(err); }
  }
  libBtn.onclick = () => { panel.hidden = !panel.hidden; if (!panel.hidden) refresh(); };

  // ── per-profile "Share": preview of exactly what is shared + copy / save / prefilled issue (texts: share.js) ──
  function renderShare() {
    if (!state.sharing) { shareBox.hidden = true; return; }
    const { profile, data } = state.sharing;
    shareBox.hidden = false;
    shareBox.textContent = '';
    const close = h('button', { class: 'x', title: t('lib.close'), 'aria-label': t('lib.close') }, '✕');
    close.onclick = () => { state.sharing = null; renderShare(); };
    shareBox.append(h('div', { class: 'libhead' }, h('h4', {}, t('lib.share.title', { name: (data && (data.issue_fields.find((f) => f[0] === 'game') || [])[1]) || profile.name })), close));
    if (!data) { shareBox.append(h('p', { class: 'hint' }, t('lib.share.nolib'))); return; }
    shareBox.append(h('p', { class: 'hint', style: 'margin:8px 0' }, t('shr.hint')));
    shareBox.append(h('div', { class: 'shrwhat' }, t('shr.what')));
    const dl = h('dl', { class: 'shrfields' });
    for (const [k, v] of data.issue_fields) dl.append(h('dt', {}, t('shr.f.' + k)), h('dd', {}, v));
    shareBox.append(dl, h('div', { class: 'shrwhat' }, t('shr.json')));
    const tx = h('textarea', { class: 'tx', id: 'shrjson', spellcheck: 'false', readonly: '' });
    tx.value = data.json;
    const msgEl = h('span', { class: 'msg', role: 'status' });
    const copy = h('button', { class: 'btn sm', id: 'shrcopy' }, t('shr.copy'));
    copy.onclick = async () => {
      try { await navigator.clipboard.writeText(data.json); msgEl.textContent = t('lib.share.copied'); } catch (e) { tx.select(); msgEl.textContent = t('lib.share.copyfail'); }
    };
    const save = h('button', { class: 'btn sm', id: 'shrsave' }, t('shr.save'));
    save.onclick = () => {
      const a = h('a', { href: URL.createObjectURL(new Blob([data.json + '\n'], { type: 'application/json' })), download: data.file_name });
      document.body.append(a); a.click(); a.remove();
      msgEl.textContent = t('shr.saved', { file: data.file_name });
    };
    const issue = h('button', { class: 'btn sm primary', id: 'shrissue' }, t('shr.issue'));
    issue.onclick = async () => {
      let note = t('shr.issue.opened');
      if (!data.issue_has_entry) {
        // too long for the link: the clipboard carries the entry, the form opens blank
        try { await navigator.clipboard.writeText(data.json); note = t('shr.issue.long'); } catch (e) { tx.select(); note = t('lib.share.copyfail'); }
      }
      try { await invoke('open_url', { url: data.issue_url }); msgEl.textContent = note; } catch (e) { say(e); }
    };
    shareBox.append(tx, h('p', { class: 'hint', style: 'margin:6px 0 0' }, t('shr.private')), h('div', { class: 'acts' }, copy, save, issue), msgEl);
  }
  async function openShare(p) {
    try { state.sharing = { profile: p, data: await invoke('share_profile', { id: p.id }) }; renderShare(); shareBox.scrollIntoView({ block: 'nearest' }); }
    catch (e) { say(e); }
  }

  // ── "Import shared profile": paste or open a file; validated by Rust before anything is added ──
  const MAX_SHARED = 64 * 1024;
  const imp = { open: false, text: '', pre: null, asking: false, conflict: null };
  const impBtn = h('button', { class: 'btn libbtn', id: 'shrimpbtn' });
  libBtn.after(impBtn);
  const impBox = h('div', { class: 'libshare', id: 'shrimport', hidden: '' });
  shareBox.after(impBox);
  function renderImport() {
    impBox.hidden = !imp.open;
    if (!imp.open) return;
    impBox.textContent = '';
    const close = h('button', { class: 'x', title: t('lib.close'), 'aria-label': t('lib.close') }, '✕');
    close.onclick = () => { imp.open = false; renderImport(); };
    impBox.append(h('div', { class: 'libhead' }, h('h4', {}, t('shr.imp.title')), close), h('p', { class: 'hint', style: 'margin:8px 0' }, t('shr.imp.hint')));
    const tx = h('textarea', { class: 'tx', id: 'shrpaste', spellcheck: 'false', placeholder: t('shr.imp.ph'), 'aria-label': t('shr.imp.ph') });
    tx.value = imp.text;
    tx.oninput = () => { imp.text = tx.value; imp.pre = null; imp.conflict = null; };
    const file = h('input', { type: 'file', accept: '.json,application/json,text/plain', hidden: '' });
    file.onchange = async () => {
      const f = file.files && file.files[0];
      if (!f) return;
      if (f.size > MAX_SHARED) { toast(t('shr.imp.toolarge'), 'warn'); return; }
      imp.text = await f.text(); imp.pre = null; imp.conflict = null; await check();
    };
    const open = h('button', { class: 'btn sm' }, t('shr.imp.file'));
    open.onclick = () => file.click();
    const chk = h('button', { class: 'btn sm primary', id: 'shrcheck' }, t('shr.imp.check'));
    chk.onclick = () => check();
    impBox.append(tx, h('div', { class: 'acts' }, open, chk, file));
    if (imp.pre) renderPre();
  }
  function renderPre() {
    const e = imp.pre;
    const box = h('div', { class: 'libcard', id: 'shrpre', style: 'margin-top:10px' });
    box.append(h('div', { class: 'nm' }, e.template ? t('shr.imp.generic', { name: e.name }) : t('shr.imp.sum', { name: e.name, list: e.exes.join(', ') })));
    if (e.description) box.append(h('p', {}, e.description));
    const facts = [];
    if (e.passthrough) facts.push(t('shr.imp.direct'));
    if (e.output) facts.push(t('shr.imp.out', { out: e.output }));
    if (e.custom_tuning) facts.push(t('shr.imp.tuning'));
    for (const f of facts) box.append(h('div', { class: 'meta' }, f));
    if (e.notes) box.append(h('div', { class: 'meta' }, e.notes));
    let inp = null;
    if (e.template) { inp = h('input', { type: 'text', placeholder: t('lib.exe.ph'), spellcheck: 'false', 'aria-label': t('lib.exe.ph') }); box.append(h('div', { class: 'ask' }, inp)); }
    const add = h('button', { class: 'btn sm primary', id: 'shradd' }, t('shr.imp.add'));
    add.onclick = () => doShareImport(inp ? [inp.value.trim()].filter(Boolean) : null, false);
    box.append(h('div', { class: 'ask' }, add));
    if (imp.conflict) {
      const c = imp.conflict[0];
      const rep = h('button', { class: 'btn sm danger' }, t('lib.conflict.replace'));
      const keep = h('button', { class: 'btn sm' }, t('lib.conflict.keep'));
      rep.onclick = () => doShareImport(imp.exes, true);
      keep.onclick = () => { imp.conflict = null; renderImport(); };
      box.append(h('div', { class: 'conf' }, t('lib.conflict', { exe: c.exe, profile: c.profile_name }), h('div', { class: 'row' }, rep, keep)));
    }
    impBox.append(box);
  }
  async function check() {
    try { imp.pre = await invoke('share_preview', { text: imp.text }); imp.conflict = null; }
    catch (err) { imp.pre = null; say(err); }
    renderImport();
  }
  async function doShareImport(exes, replace) {
    try {
      const r = await invoke('share_import', { text: imp.text, exes, replace });
      if (r.status === 'done') {
        const name = imp.pre ? imp.pre.name : '';
        toast(t(r.replaced ? 'shr.imp.replaced' : 'shr.imp.done', { name }), 'done');
        Object.assign(imp, { open: false, text: '', pre: null, conflict: null });
        renderImport();
      } else if (r.status === 'conflicts') { imp.conflict = r.conflicts; imp.exes = exes; renderImport(); }
      else if (r.status === 'bad_exe') toast(t('lib.badexe', { exe: r.bad }), 'warn');
      else if (r.status === 'needs_exe') toast(t('lib.exe.ph'), 'warn');
    } catch (err) { say(err); }
  }
  impBtn.onclick = () => { imp.open = !imp.open; renderImport(); };
  // called by renderProfiles() (index.html) for each profile row
  function decorate(row, p) {
    const b = h('button', { class: 'btn sm', title: t('lib.share.tip') }, t('lib.share'));
    b.onclick = () => openShare(p);
    row.classList.add('hasshare');
    row.insertBefore(b, row.lastElementChild);
  }

  // ── discreet suggestion notice (only while the window is visible) ──
  const bar = h('div', { id: 'libsuggest', role: 'status', hidden: '' });
  document.body.append(bar);
  let shown = null;
  function showSuggest(s) {
    if (shown && shown.id === s.id) return;
    shown = s;
    bar.textContent = '';
    const add = h('button', { class: 'btn sm primary' }, t('lib.sugg.add'));
    const nowNot = h('button', { class: 'btn sm' }, t('lib.sugg.later'));
    const never = h('button', { class: 'btn sm' }, t('lib.sugg.never'));
    add.onclick = async () => { hideSuggest(); try { const r = await invoke('library_import', { id: s.id, exes: null, replace: false }); if (r.status === 'done') toast(t('lib.done', { name: s.name }), 'done'); } catch (e) { say(e); } };
    nowNot.onclick = () => { later.add(s.id); hideSuggest(); };
    never.onclick = () => { call('library_pref', { ignore: s.id, suggestions: null }); later.add(s.id); hideSuggest(); };
    bar.append(h('div', { class: 'tx' }, t('lib.sugg.text', { name: s.name }), h('small', {}, s.exe)), h('div', { class: 'btns' }, add, nowNot, never));
    bar.hidden = false;
  }
  function hideSuggest() { shown = null; bar.hidden = true; }
  async function poll() {
    if (document.hidden || (typeof wiz !== 'undefined' && wiz.open)) return;
    try {
      const s = await invoke('library_suggest');
      if (s && !later.has(s.id)) showSuggest(s); else if (shown) hideSuggest();
    } catch (e) { /* no notice: not critical */ }
  }
  setInterval(poll, 3000);

  I18N.onChange(() => { libBtn.textContent = t('lib.btn'); impBtn.textContent = t('shr.imp.btn'); renderPanel(); renderShare(); renderImport(); if (shown) { const s = shown; shown = null; showSuggest(s); } });
  libBtn.textContent = t('lib.btn');
  impBtn.textContent = t('shr.imp.btn');
  window.Library = { decorate, refresh, poll };
})();
