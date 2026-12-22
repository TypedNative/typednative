/* Borrowed pointers remain valid only for this call; no retention or writes
   except the explicit verification-only negative control on valid elements. */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
uint64_t or_validate(void);
uint64_t cp_audit(uint64_t address,uint64_t count,uint64_t pad_address,
                  uint64_t padding,uint64_t frame,uint64_t tag) {
    uint64_t *data=(uint64_t *)(uintptr_t)address;
    uint64_t *pad=(uint64_t *)(uintptr_t)pad_address;
    if(or_validate()) {
        const char *mutation=getenv("OR_MUTATE");
        if(mutation && mutation[0]=='1') {
            if(padding>=2){pad[0]++;pad[1]--;}
            else if(count){data[0]--;tag++;}
            else abort();
        }
    }
    if(or_validate() && tag!=frame*19+7){fputs("field mismatch tag\n",stderr);exit(73);}
    uint64_t sum=tag;
    for(uint64_t i=0;i<count;i++) {
        if(or_validate() && data[i]!=frame*17+i*13){fputs("field mismatch payload\n",stderr);exit(73);}
        sum+=data[i];
    }
    for(uint64_t i=0;i<padding;i++) {
        if(or_validate() && pad[i]!=frame*13+17){fputs("field mismatch padding\n",stderr);exit(73);}
        sum+=pad[i];
    }
    return sum;
}
