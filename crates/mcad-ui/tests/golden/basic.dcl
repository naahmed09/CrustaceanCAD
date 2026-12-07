// A sample dialog with a text field, a toggle and OK/Cancel.
basic : dialog {
  label = "Set Layer";
  : edit_box {
    key = "name";
    label = "Name:";
    value = "WALLS" + "-2";
    edit_width = 20;
  }
  : toggle {
    key = "frozen";
    label = "Frozen";
    value = "0";
  }
  : button {
    key = "help";
    label = "Help";
  }
  : button {
    key = "close";
    label = "Close";
    is_cancel = true;
  }
  : ok_cancel;
}
