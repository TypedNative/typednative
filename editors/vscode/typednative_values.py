"""LLDB synthetic children for TypedNative owned arrays. Never evaluate user code."""
LIMIT = 256


class Elements:
    def __init__(self, value, _):
        self.value = value
        self.update()

    def update(self):
        raw = self.value.GetNonSyntheticValue()
        self.ptr = raw.GetChildMemberWithName("ptr")
        self.length = raw.GetChildMemberWithName("len")
        self.element = self.ptr.GetType().GetPointeeType()
        self.size = self.element.GetByteSize()
        self.base = self.ptr.GetValueAsUnsigned()
        self.count = min(self.length.GetValueAsUnsigned(), LIMIT) if self.base and self.size else 0
        return False

    def num_children(self):
        return self.count + 2

    def get_child_index(self, name):
        if name == "len":
            return 0
        if name == "ptr":
            return 1
        if name.startswith("[") and name.endswith("]") and name[1:-1].isdigit():
            index = int(name[1:-1])
            if index < self.count:
                return index + 2
        return -1

    def get_child_at_index(self, index):
        if index == 0:
            return self.length
        if index == 1:
            return self.ptr
        if 2 <= index < self.num_children():
            i = index - 2
            return self.value.CreateValueFromAddress(f"[{i}]", self.base + self.size * i, self.element)
        return None


def __lldb_init_module(debugger, _):
    debugger.HandleCommand(r"type synthetic add -x '^\[.+\]$' -l typednative_values.Elements")
    debugger.HandleCommand(r"""type summary add -x '^\[.+\]$' -e -s 'length = ${var.len}'""")
