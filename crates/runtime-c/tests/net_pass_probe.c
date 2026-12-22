/* Concatenated after net.c and net_pass.c for Linux SCM_RIGHTS conformance. */
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
#include <dirent.h>
#include <stdio.h>
#include <time.h>

void tn_gc_blocking_call(void (*fn)(void*), void* p) { fn(p); }
int64_t tn_cancel_wait_handle(int64_t token) { (void)token; return 0; }
int64_t tn_cancel_is_set(int64_t token) { return token == 1; }
int64_t tn_clock_monotonic_ns(void) {
    struct timespec t;
    assert(clock_gettime(CLOCK_MONOTONIC, &t) == 0);
    return (int64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}

static int fd_count(void) {
    DIR* dir=opendir("/proc/self/fd");
    assert(dir);
    int count=0;
    while (readdir(dir)) ++count;
    closedir(dir);
    return count;
}

static void inject(int fd, const int* rights, size_t count, unsigned char marker) {
    union { struct cmsghdr align; unsigned char bytes[CMSG_SPACE(4*sizeof(int))]; } control = {0};
    assert(count <= 4);
    struct iovec item={&marker,1};
    struct msghdr message={0};
    message.msg_iov=&item; message.msg_iovlen=1;
    message.msg_control=control.bytes; message.msg_controllen=CMSG_SPACE(count*sizeof(int));
    struct cmsghdr* part=CMSG_FIRSTHDR(&message);
    part->cmsg_level=SOL_SOCKET; part->cmsg_type=SCM_RIGHTS; part->cmsg_len=CMSG_LEN(count*sizeof(int));
    memcpy(CMSG_DATA(part),rights,count*sizeof(int));
    assert(sendmsg(fd,&message,0)==1);
}

int main(void) {
    int channel[2], payload[2];
    assert(socketpair(AF_UNIX,SOCK_STREAM|SOCK_CLOEXEC,0,channel)==0);
    assert(socketpair(AF_UNIX,SOCK_STREAM|SOCK_CLOEXEC,0,payload)==0);
    tn_net receiver={.s=channel[1]}, sender={.s=channel[0]}, source={.s=payload[0]};
    int64_t receive_handle=(int64_t)(intptr_t)&receiver;
    int64_t send_handle=(int64_t)(intptr_t)&sender;
    int64_t kind=0;
    int64_t stop=tn_clock_monotonic_ns()+INT64_C(2000000000);
    int before=fd_count();
    int file=open("/dev/null",O_RDONLY|O_CLOEXEC);
    assert(file>=0);
    inject(channel[0],&file,1,0xd0);
    assert(tn_net_pass_socket(receive_handle,0,0,stop,0,&kind)==-NE_INVALID);
    close(file);
    int mixed[4]={payload[0],payload[1],payload[0],payload[1]};
    inject(channel[0],mixed,4,0xd0);
    assert(tn_net_pass_socket(receive_handle,0,0,stop,0,&kind)==-NE_INVALID);
    inject(channel[0],payload,1,0xff);
    assert(tn_net_pass_socket(receive_handle,0,0,stop,0,&kind)==-NE_INVALID);
    assert(fd_count()==before);

    assert(tn_net_pass_socket(send_handle,(int64_t)(intptr_t)&source,0,stop,0,NULL)==0);
    assert(tn_net_pass_socket(receive_handle,0,0,stop,1,&kind)==-NE_CANCELLED);
    int64_t received=tn_net_pass_socket(receive_handle,0,0,stop,0,&kind);
    assert(received>0 && kind==1);
    tn_net* net=(tn_net*)(intptr_t)received;
    assert((fcntl(net->s,F_GETFD)&FD_CLOEXEC)!=0);
    assert((fcntl(payload[0],F_GETFL)&O_NONBLOCK)==0);
    int error=0;
    uint8_t byte=0;
    assert(tn_net_receive(net,&byte,1,&error)<0 && error==EAGAIN);
    assert(write(payload[1],"a",1)==1);
    assert(tn_net_read(received,&byte,1,100,0)==1 && byte=='a');
    assert(tn_net_close(received)==0 && fd_count()==before);

    const uint8_t localhost[16]={127,0,0,1};
    uint8_t record[24];
    int64_t listener=tn_net_listen(localhost,4,0,0,4);
    assert(listener>0 && tn_net_addr(listener,0,record)==4);
    int port=record[16]|record[17]<<8;
    int64_t tcp=tn_net_connect(localhost,4,port,0,1000,0);
    int64_t peer=tn_net_accept(listener,1000,0);
    assert(tcp>0 && peer>0);
    assert(tn_net_shutdown_write(tcp)==0);
    assert(tn_net_pass_socket(send_handle,tcp,1,stop,0,NULL)==0);
    assert(tn_net_close(tcp)==0);
    received=tn_net_pass_socket(receive_handle,0,0,stop,0,&kind);
    assert(received>0 && kind==4);
    assert(tn_net_read(peer,&byte,1,100,0)==0);
    assert(tn_net_close(received)==0 && tn_net_close(peer)==0 && tn_net_close(listener)==0);
    assert(fd_count()==before);
    close(channel[0]); close(channel[1]); close(payload[0]); close(payload[1]);
    puts("SCM_RIGHTS: ownership, type, validation and nonblocking I/O passed");
    return 0;
}
