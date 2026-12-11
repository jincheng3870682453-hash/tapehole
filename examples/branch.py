def run():
    n = int(input("n = "))
    if n > 10:
        print("big", n)
    else:
        print("small", n)
    total = 0
    k = 0
    while k < n:
        total = total + k
        k = k + 1
    print("out =", total)
    return total


if __name__ == "__main__":
    run()
