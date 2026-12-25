;;; AutoZGo.lsp — Companion AutoLISP bridge for zGo (smart VN/EN + charset detection)
;;; Load via APPLOAD (or add to Startup Suite). Run command AZGO to toggle or check status.
;;; License: GPL-3.0-or-later

(vl-load-com)

(setq *ZGO_REG_KEY* "HKEY_CURRENT_USER\\Software\\zGo\\AutoCAD")
(setq *ZGO_ACTIVE* nil)

(setq *ZGO_TEXT_CMDS*
  '("TEXT" "DTEXT" "MTEXT" "MTEDIT" "TEXTEDIT" "DDEDIT"
    "EATTEDIT" "ATTEDIT" "BATTMAN" "MLEADER" "MLEADERCONTENTEDIT"
    "QLEADER" "DIMEDIT" "LEADER"))

(defun zgo:is-text-cmd (cmd)
  (and cmd (member (strcase cmd) *ZGO_TEXT_CMDS*))
)

(defun zgo:detect-charset-from-font (font-name)
  (if (or (null font-name) (= font-name ""))
    "Unicode"
    (progn
      (setq u (strcase font-name))
      (cond
        ((or (= (substr u 1 3) ".VN")
             (wcmatch u "*.VN*")
             (wcmatch u "*TCVN*")
             (wcmatch u "ABC*")
             (= u "HOATBIF"))
         "TCVN3 (ABC)")
        ((or (= (substr u 1 4) "VNI-")
             (= (substr u 1 4) "VNI.")
             (wcmatch u "*VNI-*")
             (wcmatch u "*VNIWIN*"))
         "VNI Windows")
        (T "Unicode")
      )
    )
  )
)

(defun zgo:style-font (style-name)
  (if (and style-name (/= style-name ""))
    (progn
      (setq tbl (tblsearch "STYLE" style-name))
      (if tbl
        (progn
          (setq font (cdr (assoc 3 tbl)))
          (if (or (null font) (= font ""))
            (setq font (cdr (assoc 4 tbl)))
          )
          (if font font "")
        )
        ""
      )
    )
    ""
  )
)

(defun zgo:detect-charset-for-ename (ename)
  (if (and ename (setq edata (entget ename '("ACAD"))))
    (progn
      (setq sty (cdr (assoc 7 edata)))
      (if (null sty) (setq sty (getvar "TEXTSTYLE")))
      (setq font (zgo:style-font sty))
      (zgo:detect-charset-from-font font)
    )
    (zgo:detect-charset-from-font (zgo:style-font (getvar "TEXTSTYLE")))
  )
)

(defun zgo:write-state (lang charset)
  (vl-catch-all-apply
    '(lambda ()
       (vl-registry-write *ZGO_REG_KEY* "AutoLang" lang)
       (vl-registry-write *ZGO_REG_KEY* "AutoCharset" charset)
     )
  )
)

(defun zgo:reset-state ()
  (setq *ZGO_ACTIVE* nil)
  (zgo:write-state "Reset" "Reset")
)

(defun zgo:on-cmd-start (reactor params / cmd ss ename charset)
  (setq cmd (car params))
  (if (zgo:is-text-cmd cmd)
    (progn
      (setq ss (ssget "I"))
      (setq ename (if ss (ssname ss 0) nil))
      (setq charset (zgo:detect-charset-for-ename ename))
      (setq *ZGO_ACTIVE* T)
      (zgo:write-state "true" charset)
    )
    ;; Non-text CAD command (LINE, MOVE, TRIM, etc.): keep English.
    (zgo:write-state "false" "Unicode")
  )
)

(defun zgo:on-cmd-end (reactor params / cmd)
  (setq cmd (car params))
  (if (zgo:is-text-cmd cmd)
    (zgo:reset-state)
    (zgo:reset-state)
  )
)

(defun zgo:start-reactors ()
  (zgo:stop-reactors)
  (setq *zgo-cmd-reactor*
    (vlr-command-reactor "zGoCmdReactor"
      '((:vlr-commandWillStart . zgo:on-cmd-start)
        (:vlr-commandEnded . zgo:on-cmd-end)
        (:vlr-commandCancelled . zgo:on-cmd-end)
        (:vlr-commandFailed . zgo:on-cmd-end))))
  (zgo:reset-state)
  (princ "\n[zGo] Da kich hoat AutoZGo (tu dong V/E va bang ma cho text/attribute).")
  (princ)
)

(defun zgo:stop-reactors ()
  (if *zgo-cmd-reactor*
    (progn
      (vl-catch-all-apply 'vlr-remove (list *zgo-cmd-reactor*))
      (setq *zgo-cmd-reactor* nil)
    )
  )
)

(defun c:AZGO (/ choice)
  (initget "Bat Tat Reset")
  (setq choice (getkword "\n[zGo] Chon che do [Bat/Tat/Reset] <Bat>: "))
  (cond
    ((or (null choice) (= choice "Bat"))
     (zgo:start-reactors))
    ((= choice "Tat")
     (zgo:stop-reactors)
     (zgo:reset-state)
     (princ "\n[zGo] Da tam tat AutoZGo."))
    ((= choice "Reset")
     (zgo:reset-state)
     (princ "\n[zGo] Da dat lai trang thai Unicode/mac dinh."))
  )
  (princ)
)

;; Auto-start on APPLOAD.
(zgo:start-reactors)
